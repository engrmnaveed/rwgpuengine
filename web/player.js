// rwgpu web player: glue between the page and rwgpuengine_web.wasm.
//
// The wasm module exports a small C ABI (see crates/rwgpuengine_web/src/lib.rs):
// strings go in as (pointer, length) into linear memory, text comes back
// through rwgpu_out_ptr/rwgpu_out_len. No wasm-bindgen, no build step.
//
// Every address is relative to the page, so the same files work from
// `rwgpu serve` and from a folder made by `rwgpu export web`, at the root of
// a site or under a path. Only `rwgpu serve` sets `reload` in project.json:
// then the page polls bundle-hash.txt and reloads the game when it changes.
'use strict';

const ACTION = { up: 1, down: 2, left: 4, right: 8, confirm: 16, cancel: 32 };
const KEYS = {
  ArrowUp: 'up', KeyW: 'up', ArrowDown: 'down', KeyS: 'down',
  ArrowLeft: 'left', KeyA: 'left', ArrowRight: 'right', KeyD: 'right',
  Enter: 'confirm', Space: 'confirm', Escape: 'cancel',
};

const $ = (id) => document.getElementById(id);
const params = new URLSearchParams(location.search);
const enc = new TextEncoder();
const dec = new TextDecoder();

let w = null;              // wasm exports
let ctx = null;
let paused = false;
let pausedByError = false;  // resume automatically once the files are fixed
let pressed = 0;           // actions pressed since the last step
const held = new Set();    // actions currently held
const taps = [];           // queued taps, in frame pixels
let heldTap = null;        // stationary held touch on canvas, in frame pixels
let lastEventFrame = 0;
let bundleHash = '';
let stepMs = 1000 / 60;
let saves;
let fromLink = true;
$('save-menu').disabled = true;

// Zero-crate Web Audio engine driven by the simulation's sound list (ADR 0043).
const AudioCtor = (typeof AudioContext !== 'undefined' && AudioContext) || (typeof webkitAudioContext !== 'undefined' && webkitAudioContext) || null;
const audio = { ctx: null, loops: new Map(), music: null, musicName: null, synced: 0 };
function unlockAudio() {
  if (!AudioCtor) return null;
  if (!audio.ctx) {
    try { audio.ctx = new AudioCtor(); } catch (_) { return null; }
  }
  if (audio.ctx.state === 'suspended') audio.ctx.resume().catch(() => {});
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
function syncAudio() {
  if (!w || !w.rwgpu_sounds) return;
  w.rwgpu_sounds();
  let list;
  try { list = JSON.parse(out() || '{}'); } catch (_) { return; }
  audio.synced += 1;
  const c = audio.ctx;
  if (!c || paused) { if (paused) stopAudio(); return; }
  const seen = new Set();
  for (const s of list.sounds || []) {
    if (!s.looping) { playOneShot(c, s); continue; }
    const key = `${s.name}:${s.entity_id ?? s.entity ?? ''}`;
    seen.add(key);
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
  for (const [k, v] of audio.loops) {
    if (!seen.has(k)) { try { v.osc.stop(); } catch (_) {} audio.loops.delete(k); }
  }
  const m = list.music || null;
  if (m !== audio.musicName) {
    if (audio.music) { try { audio.music.osc.stop(); } catch (_) {} audio.music = null; }
    audio.musicName = m;
    if (m) {
      const osc = c.createOscillator(), g = c.createGain();
      osc.type = 'triangle'; osc.frequency.value = 110; g.gain.value = 0.035;
      osc.connect(g).connect(c.destination); osc.start();
      audio.music = { osc, g };
    }
  }
}

function withStr(s, fn) {
  const bytes = enc.encode(s);
  const ptr = w.rwgpu_alloc(bytes.length);
  new Uint8Array(w.memory.buffer, ptr, bytes.length).set(bytes);
  try { return fn(ptr, bytes.length); } finally { w.rwgpu_free(ptr, bytes.length); }
}

function out() {
  return dec.decode(new Uint8Array(w.memory.buffer, w.rwgpu_out_ptr(), w.rwgpu_out_len()));
}

function showProblems(text) {
  const box = $('errors');
  let lines = [];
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

function start(bundle) {
  const input = $('input').value;
  const scene = sceneChosen || !input ? $('scene').value : '';
  const status = withStr(scene, (sp, sn) => withStr(input, (ip, il) => {
    if (bundle !== undefined) {
      if (w.rwgpu_reload) return withStr(bundle, (p, n) => w.rwgpu_reload(p, n, sp, sn, ip, il));
      if (withStr(bundle, (p, n) => w.rwgpu_set_bundle(p, n))) return 1;
    }
    return w.rwgpu_start(sp, sn, ip, il);
  }));
  showProblems(out());
  if (status !== 0) {
    if (!w.rwgpu_width()) { pausedByError ||= !paused; setPaused(true); }
    return false;
  }
  $('events').innerHTML = '';
  lastEventFrame = 0;
  if (pausedByError) { pausedByError = false; setPaused(false); }
  fitCanvas();
  return true;
}

function fitCanvas() {
  const cw = w.rwgpu_width(), ch = w.rwgpu_height();
  const canvas = $('screen');
  if (ch) canvas.style.setProperty?.('--frame-ratio', String(cw / ch));
  if (canvas.width !== cw || canvas.height !== ch) { canvas.width = cw; canvas.height = ch; }
  stepMs = 1000 / w.rwgpu_tick_rate();
}

function step() {
  let down = pressed;
  for (const a of held) down |= ACTION[a];
  const tap = taps.shift();
  if (tap) {
    w.rwgpu_step(pressed, down, 1, tap[0], tap[1]);
  } else if (heldTap) {
    w.rwgpu_step(pressed, down, 2, heldTap[0], heldTap[1]);
  } else {
    w.rwgpu_step(pressed, down, 0, 0, 0);
  }
  pressed = 0;
}

function draw() {
  const width = w.rwgpu_width(), height = w.rwgpu_height();
  if (!width) return;
  // Most frames change nothing: rwgpu_present repaints only when the picture
  // did, and says so (it always does on the first frame after a start).
  if (w.rwgpu_present()) {
    const pixels = new Uint8ClampedArray(w.memory.buffer, w.rwgpu_pixels(), width * height * 4);
    ctx.putImageData(new ImageData(pixels, width, height), 0, 0);
  }
  $('frame').textContent = w.rwgpu_frame();
  w.rwgpu_hash();
  $('hash').textContent = out();
  w.rwgpu_events(lastEventFrame);
  const events = JSON.parse(out() || '[]');
  if (events.length) {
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
  syncAudio();
}

function setPaused(p) {
  paused = p;
  if (paused) stopAudio();
  $('play').textContent = paused ? 'Play' : 'Pause';
}

function restart(fromUrl, bundle) {
  if (!start(bundle)) return false;
  saves.reset(!!$('input').value || (fromUrl && (params.has('input') || params.has('frames'))));
  fromLink = fromUrl;
  const frames = fromUrl ? parseInt(params.get('frames') || '', 10) : NaN;
  if (Number.isFinite(frames)) {
    w.rwgpu_run_to(frames);
    setPaused(true);
    $('note').textContent = `ran ${frames} frames`;
  } else {
    $('note').textContent = '';
  }
  draw();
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

// Streaming compilation needs the host to send application/wasm; some static
// hosts do not, so then the module is compiled from its bytes.
async function instantiate(url) {
  try {
    return (await WebAssembly.instantiateStreaming(fetch(url), {})).instance;
  } catch (_) {
    const bytes = await (await fetch(url)).arrayBuffer();
    return (await WebAssembly.instantiate(bytes, {})).instance;
  }
}

async function main() {
  ctx = $('screen').getContext('2d');
  w = (await instantiate('player.wasm')).exports;
  // A game's own module carries its Rust code (ADR 0034): it says so first.
  if (w.rwgpu_use_game) w.rwgpu_use_game();
  const project = await (await fetch('project.json', { cache: 'no-store' })).json();
  $('project').textContent = `${project.name || '?'} · rwgpu ${project.version}`;
  if (project.name) document.title = project.name;
  $('reloads').style.display = project.reload ? '' : 'none';
  fill($('scene'), project.scenes, params.get('scene') || project.main_scene);
  sceneChosen = !!params.get('scene');
  fill($('input'), project.tests, params.get('input') || '');
  const readHash = () => fetch('bundle-hash.txt', { cache: 'no-store' });
  if (project.reload) bundleHash = await readHash().then((r) => r.ok ? r.text() : null).catch(() => null);
  const pointers = new Map();
  let start0 = null;
  let last = performance.now(), acc = 0;
  const clearInput = () => {
    pressed = 0;
    pointers.clear();
    start0 = heldTap = null;
    held.clear();
    taps.length = 0;
  };
  const resetClock = () => { last = performance.now(); acc = 0; };
  saves = rwgpuSaves(project, {
    save: () => !w.rwgpu_save(),
    restore: (text) => !withStr(text, (ptr, len) => w.rwgpu_restore(ptr, len)),
    undo: () => !w.rwgpu_undo(),
    redo: () => !w.rwgpu_redo(),
    frameLimit: w.rwgpu_save_frame_limit,
    limit: w.rwgpu_save_limit, history: w.rwgpu_history, frame: w.rwgpu_frame, out, problems: showProblems,
    pause: () => setPaused(true),
    restored() {
      fromLink = false;
      sceneChosen = true;
      pausedByError = false;
      setPaused(true);
      clearInput();
      resetClock();
      lastEventFrame = 0;
      $('events').innerHTML = '';
      fitCanvas();
      draw();
    },
  });
  const sleeping = rwgpuLifecycle(saves, () => { clearInput(); stopAudio(); }, resetClock);
  if (!await loadBundle(true)) bundleHash = null;

  $('scene').onchange = () => { sceneChosen = true; restart(false); };
  $('input').onchange = () => restart(false);
  $('play').onclick = () => setPaused(!paused);
  $('step').onclick = () => { setPaused(true); step(); draw(); };
  $('restart').onclick = () => { saves.flush(); restart(false); };

  addEventListener('keydown', (e) => {
    unlockAudio();
    const a = KEYS[e.code];
    if (!a || $('saves').open || ['SELECT', 'INPUT'].includes(e.target.tagName)
        || (e.target.tagName === 'BUTTON' && (e.code === 'Enter' || e.code === 'Space'))) return;
    saves.live();
    e.preventDefault();
    if (!e.repeat) pressed |= ACTION[a];
    held.add(a);
  });
  addEventListener('keyup', (e) => { const a = KEYS[e.code]; if (a) held.delete(a); });

  for (const b of document.querySelectorAll('.pad button')) {
    const a = b.dataset.action;
    for (const ev of ['touchstart', 'touchmove']) b.addEventListener(ev, (e) => e.preventDefault(), { passive: false });
    b.addEventListener('pointerdown', (e) => {
      unlockAudio();
      e.preventDefault();
      try { b.setPointerCapture(e.pointerId); } catch (_) {}
      b.classList.add('down');
      saves.live();
      pressed |= ACTION[a];
      held.add(a);
    });
    const up = () => { b.classList.remove('down'); held.delete(a); };
    for (const ev of ['pointerup', 'pointercancel', 'lostpointercapture']) b.addEventListener(ev, up);
  }
  addEventListener('blur', clearInput);

  // Touch first: a short touch is a tap, a still held touch sends held_taps,
  // a drag is a swipe. Swipes map to the iso axes: up-right = up (-y),
  // down-left = down (+y), up-left = left (-x), down-right = right (+x).
  const canvas = $('screen');
  const city = project.template === 'city-builder';
  const pair = () => {
    const [[x, y], [u, v]] = pointers.values();
    return { x: (x + u) / 2, y: (y + v) / 2, angle: Math.atan2(v - y, u - x), distance: Math.hypot(u - x, v - y) };
  };
  const moveCity = (...args) => {
    saves.live();
    w.rwgpu_city_camera?.(...args);
    if (paused) draw();
  };
  const toFrame = (e) => {
    const r = canvas.getBoundingClientRect();
    return [(e.clientX - r.left) * canvas.width / r.width, (e.clientY - r.top) * canvas.height / r.height];
  };
  canvas.addEventListener('pointerdown', (e) => {
    saves.live();
    unlockAudio();
    try { canvas.setPointerCapture(e.pointerId); } catch (_) {}
    if (city) {
      pointers.set(e.pointerId, toFrame(e));
      if (pointers.size > 1 || e.button === 1) { start0 = heldTap = null; return; }
    }
    start0 = toFrame(e);
    heldTap = [Math.floor(start0[0]), Math.floor(start0[1])];
  });
  canvas.addEventListener('pointermove', (e) => {
    if (city && pointers.has(e.pointerId)) {
      const before = pointers.size === 2 && pair();
      const from = pointers.get(e.pointerId), to = toFrame(e);
      pointers.set(e.pointerId, to);
      if (before) {
        const after = pair();
        if (before.distance > 2 && after.distance > 2)
          moveCity(before.x, before.y, after.x, after.y, after.distance / before.distance, (before.angle - after.angle) * 180 / Math.PI);
      } else if (pointers.size === 1 && !start0) moveCity(...from, ...to, 1, 0);
    }
    if (!start0 || !heldTap) return;
    const [x1, y1] = toFrame(e);
    if (Math.hypot(x1 - start0[0], y1 - start0[1]) >= 12) heldTap = null;
  });
  if (city) {
    $('city-help').style.display = '';
    $('swipe-help').style.display = 'none';
    canvas.addEventListener('wheel', (e) => {
      e.preventDefault();
      const at = toFrame(e);
      moveCity(...at, ...at, e.deltaY < 0 ? 1.15 : 1 / 1.15, 0);
    }, { passive: false });
  }
  canvas.addEventListener('pointerup', (e) => {
    pointers.delete(e.pointerId);
    heldTap = null;
    if (!start0) return;
    const [x0, y0] = start0, [x1, y1] = toFrame(e);
    start0 = null;
    const dx = x1 - x0, dy = y1 - y0;
    if (Math.hypot(dx, dy) < 12) { taps.push([Math.floor(x0), Math.floor(y0)]); if (paused) { step(); draw(); } return; }
    if (city) {
      taps.push([Math.floor(x0), Math.floor(y0)], [Math.floor(x1), Math.floor(y1)]);
      if (paused) { step(); step(); draw(); }
      return;
    }
    const a = dy < 0 ? (dx > 0 ? 'up' : 'left') : (dx > 0 ? 'right' : 'down');
    pressed |= ACTION[a];
    if (paused) { step(); draw(); }
  });
  for (const ev of ['pointercancel', 'lostpointercapture']) {
    canvas.addEventListener(ev, (e) => { pointers.delete(e.pointerId); start0 = null; heldTap = null; });
  }

  if (project.reload) {
    rwgpuWatch(bundleHash, readHash, () => loadBundle(fromLink));
  }

  const loop = (now) => {
    if (sleeping()) { requestAnimationFrame(loop); return; }
    acc += Math.max(0, Math.min(now - last, 250));
    last = now;
    if (!paused && w.rwgpu_width()) {
      let n = 0;
      while (acc >= stepMs && n < 5) { step(); acc -= stepMs; n++; }
      draw();
    } else {
      acc = 0;
    }
    saves.tick(now);
    requestAnimationFrame(loop);
  };
  requestAnimationFrame(loop);
}

main().catch((e) => showProblems(String(e && e.stack || e)));
