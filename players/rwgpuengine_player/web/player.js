// rwgpu web player: the page around the player module (ADR 0024).
//
// The module (rwgpu_web_bg.wasm, with the glue rwgpu_web.js that the
// `wasm-bindgen` tool writes) is rwgpuengine_player's `web` module: the
// engine's session, the native player's bindings, clock and fit, and two ways
// to show the frame: WebGPU, or the CPU reference renderer where the browser
// has no WebGPU, gives no adapter, or loses the device. This script only
// hands the module the canvas, the events and the animation frames, and puts
// on the screen what it gives back. No framework, no build step.
//
// Every address here is relative (ADR 0025): the page works wherever it is
// served, at a site's root or under a path, from `rwgpu serve` or from the
// folder `rwgpu export web` writes. The game is project.json and bundle.txt;
// only `rwgpu serve` has bundle-hash.txt, and says so with `reload`.
import init, * as rw from './rwgpu_web.js';

const PIXELS = 1, FINISHED = 2, LOST = 4, DREW = 8;
const PAD = { left: 'KeyA', up: 'KeyW', down: 'KeyS', right: 'KeyD', confirm: 'Enter' };

const $ = (id) => document.getElementById(id);
const params = new URLSearchParams(location.search);

let wasm = null;          // the module's exports (its memory)
let canvas = null;
let ctx = null;           // the 2D context, on the CPU path
let resizer = null;
let started = false;
let paused = false;
let pausedByError = false; // resume automatically once the files are fixed
let lastEventFrame = 0;
let bundleHash = '';
let saves;
let fromLink = true;
$('save-menu').disabled = true;
let finished = null;      // resolves a real-time replay of the checks

// What the page did, for people and for `cargo xtask gpu`'s browser check.
const page = { path: null, adapter: '', fallback: '', firstFrameMs: null, error: null };
window.rwgpu = page;

// Zero-crate Web Audio engine driven by the simulation's sound list (ADR 0043).
const AudioCtor = window.AudioContext || window.webkitAudioContext || null;
const audio = {
  ctx: null,
  loops: new Map(),
  music: null,
  musicName: null,
  syncCount: 0,
  oneShots: [],
  minPitch: null,
  maxPitch: null,
  lastList: { sounds: [] },
};
function ensureAudio(tryResume) {
  if (!AudioCtor) return null;
  if (!audio.ctx) {
    try { audio.ctx = new AudioCtor(); } catch (_) { return null; }
  }
  if (tryResume && audio.ctx.state === 'suspended') audio.ctx.resume().catch(() => {});
  return audio.ctx;
}
function stopAudio() {
  for (const v of audio.loops.values()) { try { v.osc.stop(); } catch (_) {} }
  audio.loops.clear();
  if (audio.music) { try { audio.music.osc.stop(); } catch (_) {} audio.music = null; audio.musicName = null; }
}
function playOneShot(c, s) {
  const now = c.currentTime;
  const osc = c.createOscillator(), g = c.createGain();
  const hit = s.name === 'hit' || s.name === 'crash';
  osc.type = hit ? 'triangle' : 'sine';
  osc.frequency.setValueAtTime((hit ? 115 : 440) * (s.pitch || 1), now);
  osc.frequency.exponentialRampToValueAtTime((hit ? 42 : 660) * (s.pitch || 1), now + (hit ? 0.14 : 0.16));
  g.gain.setValueAtTime(Math.max(0.001, (s.volume || 0.4) * 0.22), now);
  g.gain.exponentialRampToValueAtTime(0.0001, now + 0.18);
  osc.connect(g).connect(c.destination);
  osc.start(now); osc.stop(now + 0.19);
}
function syncAudio(forceActive = false) {
  if (!started) return null;
  let list;
  try { list = JSON.parse(rw.sounds() || '{"sounds":[]}'); } catch (_) { return null; }
  audio.lastList = list;
  audio.syncCount += 1;
  const sounds = list.sounds || [];
  const active = forceActive || !paused;
  const c = active ? ensureAudio(false) : audio.ctx;
  if (!active) { stopAudio(); return list; }
  const seen = new Set();
  for (const s of sounds) {
    if (typeof s.pitch === 'number') {
      if (audio.minPitch === null || s.pitch < audio.minPitch) audio.minPitch = s.pitch;
      if (audio.maxPitch === null || s.pitch > audio.maxPitch) audio.maxPitch = s.pitch;
    }
    if (!s.looping) {
      audio.oneShots.push({ name: s.name, volume: s.volume, pitch: s.pitch, entity: s.entity ?? null });
      if (audio.oneShots.length > 64) audio.oneShots.shift();
      if (c) playOneShot(c, s);
      continue;
    }
    const key = `${s.name}:${s.entity_id ?? s.entity ?? ''}`;
    seen.add(key);
    if (c) {
      let v = audio.loops.get(key);
      if (!v) {
        const osc = c.createOscillator(), filt = c.createBiquadFilter(), g = c.createGain();
        osc.type = 'sawtooth'; filt.type = 'lowpass'; filt.frequency.value = 340;
        g.gain.value = 0.0001;
        osc.connect(filt).connect(g).connect(c.destination);
        osc.start();
        v = { osc, filt, g };
        audio.loops.set(key, v);
      }
      const now = c.currentTime;
      v.osc.frequency.setTargetAtTime(55 * (s.pitch || 1), now, 0.03);
      v.filt.frequency.setTargetAtTime(220 + 260 * (s.pitch || 1), now, 0.03);
      v.g.gain.setTargetAtTime((s.volume || 0.2) * 0.12, now, 0.03);
    }
  }
  for (const [k, v] of audio.loops) {
    if (!seen.has(k)) { try { v.osc.stop(); } catch (_) {} audio.loops.delete(k); }
  }
  const m = list.music || null;
  if (m !== audio.musicName) {
    if (audio.music) { try { audio.music.osc.stop(); } catch (_) {} audio.music = null; }
    audio.musicName = m;
    if (m && c) {
      const osc = c.createOscillator(), g = c.createGain();
      osc.type = 'triangle'; osc.frequency.value = 110; g.gain.value = 0.035;
      osc.connect(g).connect(c.destination); osc.start();
      audio.music = { osc, g };
    }
  }
  return list;
}
page.audioState = () => ({
  supported: !!AudioCtor,
  state: audio.ctx ? audio.ctx.state : 'none',
  activeVoices: audio.loops.size,
  syncCount: audio.syncCount,
  minPitch: audio.minPitch,
  maxPitch: audio.maxPitch,
  oneShots: audio.oneShots.slice(),
  music: audio.musicName,
  lastList: audio.lastList,
});

function showProblems(text) {
  const box = $('errors');
  const lines = [];
  try {
    const j = JSON.parse(text);
    for (const d of j.diagnostics || []) {
      const loc = d.file ? `${d.file}${d.line ? ':' + d.line + ':' + d.column : ''}` : '';
      lines.push(`${d.severity}[${d.code}]: ${d.message}${loc ? '\n  --> ' + loc : ''}${d.hint ? '\n  = help: ' + d.hint : ''}`);
    }
    if (j.error) lines.push(j.error);
  } catch (_) { if (text) lines.push(text); }
  box.textContent = lines.join('\n\n');
  box.style.display = lines.length ? 'block' : 'none';
  $('noerrors').style.display = lines.length ? 'none' : 'block';
}

// One unobtrusive line says how the frame is drawn.
function showPath() {
  $('renderer').textContent = page.path === 'webgpu'
    ? `WebGPU · ${page.adapter}`
    : `CPU reference renderer · ${page.fallback}`;
}

// A problem from the module comes as rwgpu's JSON; the line wants its sentence.
function reason(e) {
  const text = String(e && e.message || e);
  try {
    const d = JSON.parse(text).diagnostics[0];
    return `${d.message} [${d.code}]`;
  } catch (_) { return text; }
}

// The canvas covers this many of its own pixels: device pixels on WebGPU,
// so the frame is scaled once, nearest pixel, as in the native window.
function watchSize() {
  resizer = new ResizeObserver(([entry]) => {
    const box = entry.devicePixelContentBoxSize && entry.devicePixelContentBoxSize[0];
    const w = box ? box.inlineSize : Math.round(entry.contentRect.width * devicePixelRatio);
    const h = box ? box.blockSize : Math.round(entry.contentRect.height * devicePixelRatio);
    if (w > 0 && h > 0 && page.path === 'webgpu') {
      canvas.width = w;
      canvas.height = h;
      rw.resize(w, h);
    }
  });
  try { resizer.observe(canvas, { box: 'device-pixel-content-box' }); } catch (_) { resizer.observe(canvas); }
}

// From here on the CPU reference renderer draws, on a 2D canvas of the
// frame's size that CSS scales with nearest pixels. A canvas that had a
// WebGPU context cannot give a 2D one, so it is replaced.
function useCpu(why) {
  if (resizer) { resizer.disconnect(); resizer = null; }
  if (page.path === 'webgpu' || canvas.dataset.gpu) {
    const fresh = canvas.cloneNode(false);
    canvas.replaceWith(fresh);
    canvas = fresh;
    wire(canvas);
  }
  ctx = canvas.getContext('2d');
  page.path = 'cpu';
  page.fallback = why;
  fitCanvas();
  showPath();
}

function fitCanvas() {
  const w = rw.width(), h = rw.height();
  if (!w) return;
  canvas.style.setProperty('--frame-ratio', String(w / h));
  canvas.style.aspectRatio = `${w} / ${h}`;
  if (page.path === 'cpu' && (canvas.width !== w || canvas.height !== h)) { canvas.width = w; canvas.height = h; }
}

function putPixels() {
  const w = rw.width(), h = rw.height();
  const px = new Uint8ClampedArray(wasm.memory.buffer, rw.pixels(), w * h * 4);
  ctx.putImageData(new ImageData(px, w, h), 0, 0);
}

// What a call that steps or draws asks the page to do.
function handle(flags) {
  if (flags & LOST) useCpu(rw.fallback());
  if (flags & PIXELS) putPixels();
  if ((flags & DREW) && page.firstFrameMs === null) page.firstFrameMs = performance.now();
  if ((flags & FINISHED) && finished) { const done = finished; finished = null; setPaused(true); done(); }
}

function status() {
  $('frame').textContent = rw.frame();
  $('hash').textContent = rw.state_hash();
  const events = JSON.parse(rw.events(lastEventFrame) || '[]');
  if (!events.length) return;
  const list = $('events');
  for (const e of events) {
    const li = document.createElement('li');
    li.innerHTML = `<span class="f">[${e.frame}] ${e.kind}</span> `;
    li.appendChild(document.createTextNode(e.message));
    list.prepend(li);
  }
  while (list.children.length > 200) list.lastChild.remove();
  lastEventFrame = events[events.length - 1].frame + 1;
}

async function loadBundle(fromUrl) {
  let text;
  try {
    const res = await fetch('bundle.txt', { cache: 'no-store' });
    if (!res.ok) throw new Error(`HTTP ${res.status}`);
    text = await res.text();
  } catch (e) {
    showProblems(`Could not load the project (${e.message}).`);
    return false;
  }
  return restart(fromUrl, text);
}

// A playtest plays on its own scene (its `[test] scene`), unless a scene was
// chosen (`?scene=` or the list): an empty scene lets the engine pick (ADR 0031).
let sceneChosen = false;

function start(fromUrl = false, bundle) {
  const input = $('input').value;
  const scene = sceneChosen || !input ? $('scene').value : '';
  const ok = bundle === undefined ? rw.start(scene, input) : rw.reload(bundle, scene, input);
  showProblems(rw.out());
  if (!ok) {
    if (!started) { pausedByError ||= !paused; setPaused(true); }
    return false;
  }
  started = true;
  saves.reset(!!input || (fromUrl && (params.has('input') || params.has('frames'))));
  $('events').innerHTML = '';
  lastEventFrame = 0;
  if (pausedByError) { pausedByError = false; setPaused(false); }
  fitCanvas();
  rw.resume();
  return true;
}

function setPaused(p) {
  if (paused && !p) rw.resume();
  paused = p;
  if (paused) stopAudio();
  $('play').textContent = paused ? 'Play' : 'Pause';
}

function restart(fromUrl, bundle) {
  if (!start(fromUrl, bundle)) return false;
  fromLink = fromUrl;
  const frames = fromUrl ? parseInt(params.get('frames') || '', 10) : NaN;
  if (Number.isFinite(frames)) {
    handle(rw.replay(frames));
    setPaused(true);
    $('note').textContent = `ran ${frames} frames`;
  } else {
    $('note').textContent = '';
  }
  status();
  return true;
}

function fill(select, values, chosen) {
  for (const v of values) {
    const o = document.createElement('option');
    o.value = o.textContent = v;
    select.appendChild(o);
  }
  if (chosen != null) select.value = chosen;
}

// Canvas pixels of a pointer event: the module takes them to frame pixels.
function at(e) {
  const r = canvas.getBoundingClientRect();
  return [(e.clientX - r.left) * canvas.width / r.width, (e.clientY - r.top) * canvas.height / r.height];
}

function stepped(flags) {
  handle(flags);
  status();
  syncAudio();
}

// The camera moved while the game is paused: draw it without stepping.
function redraw() {
  if (started && paused) handle(rw.redraw());
}

function wire(c) {
  const touch = (e) => e.pointerType === 'touch';
  // The browser's own gestures on the canvas (scrolling, zooming the page, a double tap, Safari's pinch) would take
  // the touches the camera needs: touch-action in the page's style, and these, stop them (ADR 0030).
  for (const ev of ['touchstart', 'touchmove', 'gesturestart', 'gesturechange', 'dblclick']) {
    c.addEventListener(ev, (e) => e.preventDefault(), { passive: false });
  }
  c.addEventListener('pointerdown', (e) => {
    saves?.live();
    ensureAudio(true);
    e.preventDefault();
    c.setPointerCapture(e.pointerId);
    rw.shift(e.shiftKey);
    rw.pointer_down(e.pointerId, touch(e), e.button, ...at(e));
    if (paused) stepped(rw.step_once());
  });
  c.addEventListener('pointermove', (e) => { rw.pointer_move(e.pointerId, touch(e), ...at(e)); redraw(); });
  c.addEventListener('pointerup', (e) => {
    rw.pointer_up(e.pointerId, touch(e), e.button, ...at(e), false);
    if (paused) stepped(rw.step_once());
  });
  c.addEventListener('pointercancel', (e) => { rw.pointer_up(e.pointerId, touch(e), e.button, ...at(e), true); redraw(); });
  c.addEventListener('contextmenu', (e) => e.preventDefault());
  c.addEventListener('wheel', (e) => { saves?.live(); e.preventDefault(); rw.wheel(e.deltaMode, e.deltaY, e.ctrlKey); }, { passive: false });
}

// For the checks (`cargo xtask gpu`): play a playtest and say where it ended.
// `realtime` plays it at the project's rate through the animation frames, as
// a person sees it; otherwise as fast as the steps go, drawing every frame
// whose picture changed.
page.play = async (input, { realtime = false } = {}) => {
  $('input').value = input;
  if (!start()) throw new Error(rw.out());
  const frames = rw.script_frames();
  const t0 = performance.now();
  if (realtime) {
    await new Promise((done) => { finished = done; rw.set_end(frames); setPaused(false); });
  } else {
    handle(rw.replay(frames));
  }
  // A browser reports a lost device later, in a promise: let a few animation frames pass (the loop goes
  // on ticking a finished session, and falls back if it must) before saying which path drew.
  for (let i = 0; i < 3; i++) await new Promise((ok) => requestAnimationFrame(ok));
  status();
  return {
    frame: rw.frame(), width: rw.width(), height: rw.height(), state: rw.state_hash(), image: rw.image_hash(),
    path: page.path, fallback: page.fallback, ms: performance.now() - t0, stats: JSON.parse(rw.stats()),
  };
};

// The frame the GPU drew, as RGBA bytes in base64; or, on the CPU path, the
// pixels the canvas shows, read back from it.
page.picture = async () => {
  let bytes;
  if (page.path === 'webgpu') {
    if (!rw.copy_frame()) throw new Error('nothing was drawn');
    try {
      const t0 = performance.now();
      while (!(bytes = rw.copied())) {
        if (performance.now() - t0 > 20000) throw new Error('no answer from the GPU in 20 s');
        await new Promise((r) => setTimeout(r, 0));
      }
    } catch (e) {
      throw new Error(`the frame did not come back from the GPU: ${e && e.message || e}; ${rw.stats()}`);
    }
  } else {
    bytes = ctx.getImageData(0, 0, canvas.width, canvas.height).data;
  }
  let s = '';
  for (let i = 0; i < bytes.length; i += 0x8000) s += String.fromCharCode.apply(null, bytes.subarray(i, i + 0x8000));
  return btoa(s);
};

page.stats = () => JSON.parse(rw.stats());

// For the audio check (`cargo xtask gpu`, ADR 0043): step a playtest frame by
// frame, driving Web Audio from the live sound list, and return audio telemetry.
page.audioProbe = (input, maxFrames = 300) => {
  $('input').value = input;
  stopAudio();
  audio.syncCount = 0;
  audio.oneShots = [];
  audio.minPitch = null;
  audio.maxPitch = null;
  if (!start()) throw new Error(rw.out());
  ensureAudio(true);
  const total = Math.min(rw.script_frames() || maxFrames, maxFrames);
  syncAudio(true);
  const pitches = [];
  for (let i = 0; i < total; i++) {
    rw.step_once();
    const list = syncAudio(true);
    if (i === 0 || i === 40 || i === 100 || i === total - 1) {
      const eng = (list && list.sounds || []).find((s) => s.name === 'engine');
      if (eng) pitches.push({ frame: rw.frame(), pitch: eng.pitch, volume: eng.volume });
    }
  }
  const st = page.audioState();
  stopAudio();
  return { ...st, pitches, frames: rw.frame() };
};

// Play a playtest to `at`, lose the GPU device as a browser can, and play on
// to the end: the CPU reference renderer takes over and the game goes on.
page.playLosing = async (input, at) => {
  $('input').value = input;
  if (!start()) throw new Error(rw.out());
  const frames = rw.script_frames();
  handle(rw.replay(at));
  const before = page.path;
  rw.lose_device();
  handle(rw.replay(frames));
  status();
  return { before, frame: rw.frame(), state: rw.state_hash(), image: rw.image_hash(), path: page.path, fallback: page.fallback };
};

// Play the scene live for `ms`: with `turn`, a right-drag turns the camera a
// little at every animation frame. Returns what the player did meanwhile.
let onFrame = null;
page.live = async (ms, { turn = false } = {}) => {
  $('input').value = '';
  if (!start()) throw new Error(rw.out());
  const r = canvas.getBoundingClientRect();
  let x = canvas.width / 2;
  const y = canvas.height / 2;
  if (turn) {
    rw.pointer_down(1, false, 2, x, y);
    onFrame = () => { x += 2 * canvas.width / r.width; rw.pointer_move(1, false, x, y); };
  }
  setPaused(false);
  const t0 = performance.now(), f0 = rw.frame();
  await new Promise((done) => setTimeout(done, ms));
  onFrame = null;
  if (turn) rw.pointer_up(1, false, 2, x, y, false);
  setPaused(true);
  return { ms: performance.now() - t0, frames: rw.frame() - f0, stats: JSON.parse(rw.stats()) };
};

// For the touch check (`cargo xtask gpu`, ADR 0030): the scene played live and paused, so that only the touches
// step it (a finger that comes down or goes up takes one step, as on a paused page), with the input recorded.
page.touchStart = () => {
  $('input').value = '';
  if (!start()) throw new Error(rw.out());
  setPaused(true);
  rw.record(true);
  return page.geometry();
};
page.geometry = () => {
  const r = canvas.getBoundingClientRect();
  return { left: r.left, top: r.top, width: r.width, height: r.height, frame: [rw.width(), rw.height()],
    scrollY, scale: window.visualViewport ? visualViewport.scale : 1, touchAction: getComputedStyle(canvas).touchAction };
};
page.screenPoint = (x, y) => JSON.parse(rw.screen_point(x, y, 0));
page.touchStep = () => stepped(rw.step_once());
page.touchState = () => ({ camera: JSON.parse(rw.camera()), camera_text: rw.camera(), frame: rw.frame(), state: rw.state_hash(),
  spawned: JSON.parse(rw.events(0)).filter((e) => e.kind === 'spawned').length, recorded: JSON.parse(rw.recorded()) });

async function main() {
  wasm = await init({ module_or_path: new URL('rwgpu_web_bg.wasm', import.meta.url) });
  canvas = $('screen');
  wire(canvas);
  const want = params.get('renderer');
  if (want === 'cpu') {
    rw.use_cpu('asked for with ?renderer=cpu');
  } else if (!navigator.gpu) {
    rw.use_cpu('this browser has no WebGPU');
  } else {
    try {
      canvas.dataset.gpu = '1';
      page.adapter = await rw.gpu_open(canvas, want === 'software');
      page.path = 'webgpu';
      // The browser names the adapter it gives for the same request.
      const a = await navigator.gpu.requestAdapter({ powerPreference: 'high-performance', forceFallbackAdapter: want === 'software' });
      const info = a && a.info;
      const name = info && [info.vendor, info.architecture, info.description].filter((s) => s).join(' ');
      if (name) page.adapter = `${name}${info.isFallbackAdapter ? ' (software)' : ''}`;
    } catch (e) {
      rw.use_cpu(reason(e));
    }
  }
  if (page.path === 'webgpu') { showPath(); watchSize(); } else { useCpu(rw.fallback()); }

  const project = await (await fetch('project.json', { cache: 'no-store' })).json();
  $('project').textContent = `${project.name || '?'} · rwgpu ${project.version}`;
  if (project.name) document.title = project.name;
  $('reloads').style.display = project.reload ? '' : 'none';
  fill($('scene'), project.scenes, params.get('scene') || project.main_scene);
  sceneChosen = !!params.get('scene');
  fill($('input'), project.tests, params.get('input') || '');
  const readHash = () => fetch('bundle-hash.txt', { cache: 'no-store' });
  if (project.reload) bundleHash = await readHash().then((r) => r.ok ? r.text() : null).catch(() => null);
  saves = rwgpuSaves(project, {
    save: rw.save, restore: rw.restore, undo: rw.undo, redo: rw.redo, limit: rw.save_limit, history: rw.history, frame: rw.frame,
    frameLimit: rw.save_frame_limit, out: rw.out, problems: showProblems,
    pause: () => { setPaused(true); rw.blur(); },
    restored() {
      fromLink = false;
      sceneChosen = started = true;
      pausedByError = false;
      finished = null;
      setPaused(true);
      lastEventFrame = 0;
      $('events').innerHTML = '';
      fitCanvas();
      handle(rw.redraw());
      status();
    },
  });
  const sleeping = rwgpuLifecycle(saves, () => { rw.blur(); stopAudio(); }, rw.resume);
  if (!await loadBundle(true)) bundleHash = null;

  $('scene').onchange = () => { sceneChosen = true; restart(false); };
  $('input').onchange = () => restart(false);
  $('play').onclick = () => setPaused(!paused);
  $('step').onclick = () => { setPaused(true); stepped(rw.step_once()); };
  $('restart').onclick = () => { saves.flush(); restart(false); };

  const typing = (e) => $('saves').open || ['SELECT', 'INPUT', 'TEXTAREA'].includes(e.target.tagName)
    || (e.target.tagName === 'BUTTON' && (e.code === 'Enter' || e.code === 'Space'));
  addEventListener('keydown', (e) => {
    ensureAudio(true);
    if (typing(e)) return;
    rw.shift(e.shiftKey);
    if (rw.key(e.code, true, e.repeat)) { saves.live(); e.preventDefault(); redraw(); }
  });
  addEventListener('keyup', (e) => { rw.shift(e.shiftKey); rw.key(e.code, false, false); });
  addEventListener('blur', () => rw.blur());

  for (const b of document.querySelectorAll('.pad button')) {
    const code = PAD[b.dataset.action];
    for (const ev of ['touchstart', 'touchmove']) b.addEventListener(ev, (e) => e.preventDefault(), { passive: false });
    b.addEventListener('pointerdown', (e) => {
      ensureAudio(true);
      e.preventDefault();
      try { b.setPointerCapture(e.pointerId); } catch (_) {}
      b.classList.add('down');
      saves.live();
      rw.key(code, true, false);
    });
    const up = () => { b.classList.remove('down'); rw.key(code, false, false); };
    for (const ev of ['pointerup', 'pointercancel', 'lostpointercapture']) b.addEventListener(ev, up);
  }
  // The camera's buttons, outside the frame: the keys Q, E, V and Home, for a player with no keyboard.
  for (const b of document.querySelectorAll('.camera button')) {
    const code = b.dataset.key;
    b.addEventListener('pointerdown', (e) => { e.preventDefault(); saves.live(); rw.key(code, true, false); redraw(); });
    for (const ev of ['pointerup', 'pointerleave', 'pointercancel']) b.addEventListener(ev, () => rw.key(code, false, false));
  }

  if (project.reload) {
    rwgpuWatch(bundleHash, readHash, () => loadBundle(fromLink));
  }

  // The module steps at the project's rate whatever the display does, and
  // draws only when the picture changed. A hidden tab gets no animation
  // frames. When it returns we restart the fixed-step clock.
  // A paused page steps nothing and draws nothing, but the module still sees
  // every animation frame: what it has to show again (a resized canvas, which
  // the browser clears; a texture the canvas did not give; a lost device) is
  // shown at the next one, as when it plays.
  page.frames = 0;
  const loop = (now) => {
    if (sleeping()) { requestAnimationFrame(loop); return; }
    page.frames += 1;
    if (onFrame) onFrame();
    if (started && !paused) stepped(rw.tick(now));
    else if (started) handle(rw.redraw());
    saves.tick(now);
    requestAnimationFrame(loop);
  };
  requestAnimationFrame(loop);
  page.ready = true;
}

main().catch((e) => { page.error = String(e && e.stack || e); showProblems(page.error); });
