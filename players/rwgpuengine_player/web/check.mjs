// The web player in a real browser, run without a person (ADR 0024).
// `cargo xtask gpu` runs it; it needs Node and a Chromium browser, nothing else.
//
//   node check.mjs --rwgpu <rwgpu> --player <web player folder> --out <folder>
//                  [--browser <program>] [--paths webgpu,cpu,software] [--measure] [--touch]
//                  [--export <folder> [--base /path/]]
//                  <example> ...
//
// For each example it starts `rwgpu serve <example> --port 0 --web-player <folder>`
// (or, with --export, serves <folder>/<example's name>, or <folder> itself when it
// holds an index.html: a folder `rwgpu export web` wrote, from a plain static host
// under --base, web/static-host.mjs, ADR 0025)
// and opens the page once per path: `webgpu` (the page as a person gets it: WebGPU
// where the browser gives an adapter), `cpu` (?renderer=cpu, the CPU reference
// renderer) and `software` (?renderer=software, the browser's fallback adapter).
// Each playtest is played to its end and the page reports the frame, the state
// hash and the reference's image hash. On a WebGPU path the frame the GPU drew is
// written to <out> with a line in <out>/frames.txt, for `gpu_check --web-frames`;
// on the CPU path the canvas is read back into a file too, for xtask to hash. On Tiny Town, on both paths, a
// replay link is opened and left paused, and what the screen shows is read with screenshots: on arrival, after
// the canvas is resized and after the viewport is resized (pausedCheck). `--measure` adds, on
// Tiny Town: a playtest replayed in real time, the device lost halfway through a
// playtest, the scene left alone for 3 s, and the camera turning for 3 s. `--touch`
// adds, on Tiny Town, every camera move made by touch alone through DevTools on a
// phone-sized page (ADR 0030): the moves the page made, its state and its camera, for
// xtask to replay as a playtest with `rwgpu run`.
//
// The browser runs headless with a profile folder of its own under <out>,
// removed after; it is driven over the DevTools protocol on a pipe. The result
// is one JSON object on stdout; the judging is xtask's. Exit code 1 only when
// the check itself could not run. With --export it also lists, per example,
// every request that was not answered from the folder and every file of the
// folder that nothing asked for.
import { spawn, spawnSync } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { basename, join, resolve } from 'node:path';
import { gzipSync, inflateSync } from 'node:zlib';
import { host } from '../../../web/static-host.mjs';

const argv = process.argv.slice(2);
const opt = (name, dflt) => { const i = argv.indexOf(name); return i >= 0 ? argv.splice(i, 2)[1] : dflt; };
const has = (name) => { const i = argv.indexOf(name); if (i >= 0) argv.splice(i, 1); return i >= 0; };
const rwgpu = resolve(opt('--rwgpu', 'rwgpu'));
const player = resolve(opt('--player', 'target/web-player'));
const out = resolve(opt('--out', 'target/web-check'));
const paths = opt('--paths', 'webgpu,cpu').split(',');
const measure = has('--measure');
const touching = has('--touch');
const exportArg = opt('--export');
const exported = exportArg && resolve(exportArg);
const base = opt('--base', '/');
const examples = argv.map((e) => resolve(e));
const T0 = Date.now();
const log = (...a) => console.error(`[${((Date.now() - T0) / 1000).toFixed(1)} s]`, ...a);

// A Chromium browser: --browser, RWGPU_BROWSER, or where the usual ones live.
function browser() {
  const given = opt('--browser', process.env.RWGPU_BROWSER);
  if (given) return given;
  const fixed = {
    darwin: ['/Applications/Google Chrome.app/Contents/MacOS/Google Chrome', '/Applications/Chromium.app/Contents/MacOS/Chromium',
      '/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge'],
    win32: ['C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe', 'C:\\Program Files (x86)\\Google\\Chrome\\Application\\chrome.exe',
      'C:\\Program Files (x86)\\Microsoft\\Edge\\Application\\msedge.exe'],
  }[process.platform] || [];
  const found = fixed.find((p) => existsSync(p));
  if (found) return found;
  for (const name of ['google-chrome', 'google-chrome-stable', 'chromium', 'chromium-browser', 'microsoft-edge']) {
    const r = spawnSync(process.platform === 'win32' ? 'where' : 'which', [name], { encoding: 'utf8' });
    if (r.status === 0 && r.stdout.trim()) return r.stdout.split(/\r?\n/)[0].trim();
  }
  return null;
}

// Run inside Chromium. Exercise the same controls as a player, including
// importing a corrupt save while a good game is still loaded.
async function savesCheck() {
  const el = (id) => document.getElementById(id);
  const click = (id) => el(id).click();
  const state = () => el('hash').textContent;
  const check = (ok, name) => { if (!ok) throw new Error(name + ': ' + el('save-status').textContent); };
  const upload = async (text) => {
    const transfer = new DataTransfer();
    transfer.items.add(new File([text], 'town.rwsave'));
    const picker = el('save-picker');
    picker.files = transfer.files;
    await picker.onchange();
  };
  click('save-menu');
  check(el('save-local').disabled, 'manual save must be disabled in a replay');
  click('close-saves');
  window.rwgpu.touchStart();
  window.rwgpu.touchStep();
  const first = state();
  click('save-menu');
  click('save-local');
  const key = Object.keys(localStorage).find((k) => k.startsWith('rwgpu:') && k.endsWith(':manual'));
  const save = localStorage.getItem(key);
  check(save && save.length > 0, 'missing local save');
  click('close-saves');
  window.rwgpu.touchStep();
  const second = state();
  check(first !== second, 'step after save');
  click('save-menu');
  await upload('invalid');
  check(state() === second && el('save-status').textContent.includes('E0316'), 'corrupt import must be atomic');
  await upload(save);
  check(state() === first && !el('saves').open, 'portable file round-trip');
  window.rwgpu.touchStep();
  check(state() === second, 'continuation after restore');
  click('save-menu');
  click('load-local');
  check(state() === first, 'browser save round-trip');
  // A half-written edit during development must preserve the old files
  // as well as the active session that was built from them.
  const rw = await import('./rwgpu_web.js');
  check(!rw.reload('rwgpu-bundle 1\n', '', ''), 'invalid reload accepted');
  check(rw.state_hash() === first && rw.restore(save), 'failed reload lost the active game');
}

function historyCheck() {
  const el = (id) => document.getElementById(id);
  const state = () => el('hash').textContent;
  const built = state();
  el('save-menu').click();
  el('undo').click();
  if (state() === built) throw new Error('Undo build: ' + el('save-status').textContent);
  el('save-menu').click();
  el('redo').click();
  if (state() !== built) throw new Error('Redo build: ' + el('save-status').textContent);
}

// The browser, headless, on a DevTools pipe.
async function launch(program, flags) {
  mkdirSync(out, { recursive: true });
  const profile = mkdtempSync(join(out, 'profile-'));
  const args = ['--headless', '--remote-debugging-pipe', `--user-data-dir=${profile}`, '--no-first-run',
    '--no-default-browser-check', '--use-mock-keychain', '--password-store=basic', '--mute-audio', ...flags, 'about:blank'];
  const child = spawn(program, args, { stdio: ['ignore', 'ignore', 'pipe', 'pipe', 'pipe'] });
  let stderr = '';
  child.stderr.on('data', (d) => { stderr = (stderr + d).slice(-4000); });
  const [w, r] = [child.stdio[3], child.stdio[4]];
  // A browser that exits resets its end of the pipes: that is not an error here.
  w.on('error', () => {});
  r.on('error', () => {});
  const waiting = new Map();
  const events = [];
  const notes = [];
  let id = 0, buf = '';
  r.on('data', (d) => {
    buf += d;
    for (let i; (i = buf.indexOf('\0')) >= 0; buf = buf.slice(i + 1)) {
      const m = JSON.parse(buf.slice(0, i));
      if (m.method === 'Runtime.exceptionThrown') events.push(m.params.exceptionDetails.exception?.description || 'an exception');
      if (m.method === 'Runtime.consoleAPICalled' && m.params.type === 'error') {
        events.push(m.params.args.map((a) => a.value ?? a.description).join(' '));
      }
      // What the browser itself says (WebGPU's validation messages, for one): reported, not judged.
      if (m.method === 'Runtime.consoleAPICalled' && m.params.type === 'warning') notes.push(m.params.args.map((a) => a.value ?? a.description).join(' '));
      if (m.method === 'Log.entryAdded' && ['error', 'warning'].includes(m.params.entry.level)) notes.push(`${m.params.entry.source}: ${m.params.entry.text}`);
      const p = waiting.get(m.id);
      if (p) { waiting.delete(m.id); m.error ? p[1](new Error(`${m.error.message}`)) : p[0](m.result); }
    }
  });
  const send = (method, params = {}, sessionId) => new Promise((ok, no) => {
    waiting.set(++id, [ok, no]);
    w.write(JSON.stringify({ id, method, params, ...(sessionId ? { sessionId } : {}) }) + '\0');
  });
  const exited = new Promise((ok) => child.on('exit', ok));
  const { product } = await send('Browser.getVersion');
  return {
    product,
    events,
    notes,
    stderr: () => stderr,
    async open(url, { phone = false, view = null, style = null } = {}) {
      const { targetId } = await send('Target.createTarget', { url: 'about:blank' });
      const { sessionId } = await send('Target.attachToTarget', { targetId, flatten: true });
      await send('Runtime.enable', {}, sessionId);
      await send('Log.enable', {}, sessionId);
      // The page's viewport in CSS pixels, at one device pixel each.
      const viewport = ([width, height]) => send('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor: 1, mobile: phone }, sessionId);
      if (phone || view) await viewport(view || PHONE);
      if (style) {
        // CSS of the check's own, in the page's head before the page's script runs.
        const add = `const s = document.createElement('style'); s.textContent = ${JSON.stringify(style)}; document.head.appendChild(s);`;
        await send('Page.enable', {}, sessionId);
        await send('Page.addScriptToEvaluateOnNewDocument', { source: `(() => { const add = () => { if (!document.head) return false; ${add} return true; };
          if (!add()) new MutationObserver((_, o) => { if (add()) o.disconnect(); }).observe(document, { childList: true, subtree: true }); })();` }, sessionId);
      }
      if (phone) {
        // A small touch screen: the page is longer than the screen, so a touch the page let through would scroll it.
        await send('Emulation.setTouchEmulationEnabled', { enabled: true, maxTouchPoints: 5 }, sessionId);
      }
      await send('Page.navigate', { url }, sessionId);
      const evaluate = async (expression, seconds = 120) => {
        let timer;
        const timeout = new Promise((_, no) => {
          timer = setTimeout(() => no(new Error(`no answer in ${seconds} s to ${expression.slice(0, 80)}`)), seconds * 1000);
        });
        try {
          const res = await Promise.race([timeout, send('Runtime.evaluate', { expression, awaitPromise: true, returnByValue: true }, sessionId)]);
          const ex = res.exceptionDetails;
          if (ex) throw new Error(`${ex.exception?.description || ex.exception?.value || ex.text}\n  the page also said: ${[...events, ...notes].join(' | ')}`);
          return res.result.value;
        } finally {
          clearTimeout(timer);
        }
      };
      let ready;
      try {
        ready = await evaluate(`new Promise((ok) => { const t = setInterval(() => { const p = window.rwgpu;
          if (p && ((p.ready && p.firstFrameMs !== null) || p.error)) { clearInterval(t); ok(JSON.stringify({ error: p.error, path: p.path, adapter: p.adapter,
          fallback: p.fallback, firstFrameMs: p.firstFrameMs })); } }, 10); })`, 60);
      } catch (e) {
        // Say what the page was doing.
        const state = await evaluate(`JSON.stringify({ url: location.href, readyState: document.readyState, hidden: document.hidden,
          visibility: document.visibilityState, now: performance.now(), page: window.rwgpu || null })`, 5).catch((f) => String(f));
        throw new Error(`${e.message.split('\n')[0]}; the page: ${state}`);
      }
      // Fingers on the page, as a touch screen sends them: every finger still down, in CSS pixels.
      const touch = (type, points) => send('Input.dispatchTouchEvent', { type, touchPoints: points }, sessionId);
      // What the screen shows in a box of CSS pixels, as the browser composited it: a PNG, in base64.
      const screenshot = async (box) => (await send('Page.captureScreenshot', { format: 'png', clip: { ...box, scale: 1 } }, sessionId)).data;
      return { ready: JSON.parse(ready), evaluate, touch, viewport, screenshot, close: () => send('Target.closeTarget', { targetId }) };
    },
    async close() {
      // The browser may exit before it answers this: do not wait for the answer.
      send('Browser.close').catch(() => {});
      const quit = (ms) => {
        let timer;
        return Promise.race([exited, new Promise((ok) => { timer = setTimeout(ok, ms); })]).finally(() => clearTimeout(timer));
      };
      await quit(1000);
      if (child.exitCode === null && child.signalCode === null) { child.kill(); await quit(1000); }
      if (child.exitCode === null && child.signalCode === null && process.platform !== 'win32') {
        child.kill('SIGKILL');
        await quit(1000);
      }
      // Release the DevTools and stderr pipes so an orphaned helper cannot hold Node's exit open.
      w.destroy();
      r.destroy();
      child.stderr.destroy();
      // On Windows Chrome's crash handler can hold the folder a moment longer; it is under <out>, which is ignored.
      try { rmSync(profile, { recursive: true, force: true, maxRetries: 5, retryDelay: 100 }); } catch (_) { /* left */ }
    },
  };
}

// `rwgpu serve` on a free port; resolves to its address.
function serve(example) {
  const child = spawn(rwgpu, ['serve', example, '--port', '0', '--web-player', player], { stdio: ['ignore', 'pipe', 'pipe'] });
  let text = '';
  return new Promise((ok, no) => {
    const failed = () => no(new Error(`rwgpu serve ${example} did not start: ${text}`));
    child.on('exit', failed);
    const take = (d) => {
      text += d;
      const m = text.match(/at (http:\/\/127\.0\.0\.1:\d+\/)/);
      if (m) { child.off('exit', failed); ok({ url: m[1], line: text.split('\n')[0], stop: () => child.kill() }); }
    };
    child.stdout.on('data', take);
    child.stderr.on('data', (d) => { text += d; });
  });
}

// A folder `rwgpu export web` wrote for the example (<export>/<name>, or <export>
// itself when it holds a page), from a plain static host.
async function serveExported(example) {
  const folder = existsSync(join(exported, 'index.html')) ? exported : join(exported, basename(example));
  const site = await host(folder, base);
  return { url: site.url, line: `a plain static host serves ${folder} at ${site.url}`, site, folder, stop: () => site.close() };
}

const QUERY = { webgpu: '', cpu: '?renderer=cpu', software: '?renderer=software' };
// The whole frame shows on it, and the page is longer than it.
const PHONE = [700, 700];

// Use real touches, a real 20-second interval and a second foreground tab.
// The backgrounded game must flush the second house on visibilitychange,
// before the next periodic save. The replay tab should only read that slot.
async function tabletResume(b, url) {
  const live = await b.open(url, { phone: true, view: [1024, 768] });
  const slot = `localStorage.getItem(Object.keys(localStorage).find(k => k.startsWith('rwgpu:') && k.endsWith(':auto')))`;
  const tap = async (tab, x, y) => {
    await tab.touch('touchStart', [{ x, y, id: 1 }]);
    await tab.touch('touchEnd', []);
  };
  const geometry = await live.evaluate('window.rwgpu.touchStart()');
  const house = async (x, y, count) => {
    await tap(live, geometry.left + x * geometry.width / geometry.frame[0],
      geometry.top + y * geometry.height / geometry.frame[1]);
    const s = await live.evaluate('window.rwgpu.touchState()');
    if (s.spawned !== count) throw new Error(`tablet build ${count} failed at ${x},${y}: ${JSON.stringify(s)}`);
    return s.state;
  };
  if (await live.evaluate(slot)) throw new Error('fresh tablet page unexpectedly has an autosave');
  // Measure on the same monotonic clock that arms the autosave. The
  // host's wall clock can jump while a tablet is waiting for a frame.
  const start = await live.evaluate(`(() => {
    window.saveVisibility = [];
    document.addEventListener('visibilitychange', () => window.saveVisibility.push(document.visibilityState));
    return performance.now();
  })()`);
  const deadline = performance.now() + 35000;
  await house(384, 192, 1);
  let first;
  do {
    await new Promise((ok) => setTimeout(ok, 250));
    first = await live.evaluate(slot);
    if (performance.now() > deadline) throw new Error('tablet autosave never arrived');
  } while (!first);
  const elapsed = Math.round(await live.evaluate('performance.now()') - start);
  if (elapsed < 19900) {
    const visibility = await live.evaluate('window.saveVisibility');
    throw new Error(`tablet saved early at ${elapsed} ms (visibility changes: ${visibility.join(', ')})`);
  }
  const expected = await house(224, 208, 2);
  const replay = await b.open(url + (url.includes('?') ? '&' : '?') + 'frames=1', { phone: true, view: [768, 1024] });
  if (!(await live.evaluate('document.hidden'))) throw new Error('tablet tab did not enter the background');
  const second = await replay.evaluate(slot);
  if (!second || first === second) throw new Error('hidden tablet did not save its latest edit');
  for (const id of ['save-menu', 'resume-save']) {
    const [x, y] = await replay.evaluate(`(() => {
      const btn = document.getElementById('${id}');
      const r = btn.getBoundingClientRect();
      if (btn.disabled || !r.width || !r.height) throw new Error('unavailable: ${id}');
      return [r.x + r.width / 2, r.y + r.height / 2];
    })()`);
    await tap(replay, x, y);
    await replay.evaluate('new Promise(ok => requestAnimationFrame(() => requestAnimationFrame(() => ok(true))))');
  }
  const restored = await replay.evaluate('window.rwgpu.touchState().state');
  if (restored !== expected || second !== await replay.evaluate(slot)) throw new Error('tablet resume lost progress');
  await replay.close();
  await live.close();
  log(`  tablet: saved after ${elapsed} ms, flushed when hidden, resumed both houses in portrait`);
}

// Every camera move by touch alone, on Tiny Town (ADR 0030), with taps that build between them: what the moved
// camera shows decides what they build. The page plays live and paused, so each finger that comes down or goes up
// takes one step. Returns the page's record of what it did (camera moves, taps), its state and camera after each
// gesture, and what it checked; xtask replays the record natively and holds the state and the camera to it.
async function touchCheck(b, url) {
  const tab = await b.open(url, { phone: true });
  const ev = async (js) => tab.evaluate(js);
  const g = await ev('window.rwgpu.touchStart()');
  // A frame pixel to the CSS pixel showing it.
  const css = ([fx, fy], id) => ({ x: g.left + fx * g.width / g.frame[0], y: g.top + fy * g.height / g.frame[1], id });
  const fingers = async (type, points) => tab.touch(type, points.map(([p, id]) => css(p, id)));
  const state = async () => ev('window.rwgpu.touchState()');
  const steps = [];
  const after = async (name) => { const s = await state(); steps.push({ name, camera: s.camera, frame: s.frame, spawned: s.spawned }); return s; };
  // Paths of each finger, sampled `n` times between `from` and `to` (frame pixels).
  const path = (from, to, k, n) => from.map((p, i) => [p[0] + (to[i][0] - p[0]) * k / n, p[1] + (to[i][1] - p[1]) * k / n]);
  const gesture = async (from, to, n = 12) => {
    const ids = from.map((_, i) => i + 1);
    for (let i = 0; i < from.length; i++) await fingers('touchStart', from.slice(0, i + 1).map((p, j) => [p, ids[j]]));
    for (let k = 1; k <= n; k++) await fingers('touchMove', path(from, to, k, n).map((p, j) => [p, ids[j]]));
    for (let i = from.length - 1; i >= 0; i--) await fingers('touchEnd', to.slice(0, i).map((p, j) => [p, ids[j]]));
  };
  const twist = async (center, radius, deg, n = 12) => {
    const at = (a) => { const r = a * Math.PI / 180; return [[center[0] - radius * Math.cos(r), center[1] - radius * Math.sin(r)],
      [center[0] + radius * Math.cos(r), center[1] + radius * Math.sin(r)]]; };
    const ids = [1, 2];
    await fingers('touchStart', [[at(0)[0], 1]]);
    await fingers('touchStart', at(0).map((p, j) => [p, ids[j]]));
    for (let k = 1; k <= n; k++) await fingers('touchMove', at(deg * k / n).map((p, j) => [p, ids[j]]));
    const end = at(deg);
    await fingers('touchEnd', [[end[0], 1]]);
    await fingers('touchEnd', []);
  };
  const tap = async (p) => gesture([p], [p], 0);
  const tapCell = async (x, y) => {
    const p = await ev(`window.rwgpu.screenPoint(${x}, ${y})`);
    await tap([Math.floor(p[0]) + 0.5, Math.floor(p[1]) + 0.5]);
  };
  const start = await after('start');
  // One finger drags the island (Tiny Town has no mover): a pan.
  await gesture([[320, 240]], [[240, 280]]);
  await after('pan');
  await tapCell(4, 1);                                  // a house (the tool it starts with)
  await after('tap');
  // Two fingers move apart, one of them still: a pinch, 1.5 times.
  await gesture([[260, 220], [340, 220]], [[260, 220], [380, 220]]);
  const pinched = await after('pinch');
  await tap([246.5, 442.5]);                            // the Tree button: the HUD does not move with the camera
  await tapCell(8, 2);
  await after('tap');
  // A twist of 40 degrees clockwise: a quarter turn when the fingers let go.
  await twist([320, 240], 60, 40);
  await after('twist');
  await tapCell(3, 5);
  await after('tap');
  // A tap of two fingers: perspective.
  await gesture([[280, 240], [360, 240]], [[280, 240], [360, 240]], 0);
  await after('two-finger tap');
  // One finger drags far past the island's edge: the center stops at it.
  await gesture([[600, 240]], [[40, 240]], 20);
  await after('pan past the edge');
  // A tap of three fingers: the scene's camera.
  await gesture([[240, 200], [320, 200], [400, 200]], [[240, 200], [320, 200], [400, 200]], 0);
  await after('three-finger tap');
  await tapCell(6, 2);
  const page = await ev('window.rwgpu.geometry()');
  if (g.top + g.height > PHONE[1]) throw new Error(`the frame does not fit on the phone's screen: ${JSON.stringify(g)}`);
  // Hold a touch button on the pad across 6 steps, sliding past its edge:
  // pointer capture keeps the hold active without scrolling the page (ADR 0030).
  const padUp = await ev(`(() => { const b = document.querySelector('.pad button[data-action="up"]'); b.scrollIntoView({ block: 'center' }); const r = b.getBoundingClientRect(); return [r.left + r.width / 2, r.top + r.height / 2, scrollY]; })()`);
  await tab.touch('touchStart', [{ x: padUp[0], y: padUp[1], id: 7 }]);
  for (let k = 0; k < 3; k++) await ev('window.rwgpu.touchStep()');
  await tab.touch('touchMove', [{ x: padUp[0] + 45, y: padUp[1], id: 7 }]);
  for (let k = 0; k < 3; k++) await ev('window.rwgpu.touchStep()');
  await tab.touch('touchEnd', []);
  const padScrollAfter = await ev('scrollY');
  const end = await after('held pad');
  await ev('window.scrollTo(0, 0)');
  // The same drag on the line under the canvas does scroll the page: the check would see a scroll.
  const below = await ev(`(() => { const r = document.getElementById('renderer').getBoundingClientRect(); return [r.left + r.width / 2, r.top + r.height / 2]; })()`);
  await tab.touch('touchStart', [{ x: below[0], y: below[1], id: 9 }]);
  for (let k = 1; k <= 10; k++) await tab.touch('touchMove', [{ x: below[0], y: below[1] - 30 * k, id: 9 }]);
  await tab.touch('touchEnd', []);
  await new Promise((ok) => setTimeout(ok, 300));
  const control = await ev('window.rwgpu.geometry()');
  // Both orientations need a reachable close button, even when the
  // keyboard or a short viewport makes the modal itself scroll.
  for (const size of [[320, 568], [568, 320]]) {
    await tab.viewport(size);
    const bad = await ev(`(() => {
      scrollTo(0, 0);
      const menu = document.getElementById('save-menu');
      const fit = (button) => {
        const r = button.getBoundingClientRect();
        return r.height >= 44 && r.top >= 0 && r.bottom <= innerHeight && r.left >= 0 && r.right <= innerWidth;
      };
      if (!fit(menu)) return menu.id;
      menu.click();
      const panel = document.getElementById('saves');
      for (const button of panel.querySelectorAll('button:not([hidden])')) {
        button.scrollIntoView({ block: 'nearest' });
        if (!fit(button)) return button.id;
      }
      panel.close();
      return '';
    })()`);
    if (bad) throw new Error(`save control ${bad} does not fit ${size.join(' x ')}`);
  }
  await tab.close();

  const cam = (s) => steps.find((x) => x.name === s).camera;
  const near = (a, b, d) => Math.abs(a - b) <= d;
  const checks = [];
  const check = (name, ok, detail) => checks.push({ name, ok: !!ok, detail: JSON.stringify(detail) });
  const pan = cam('pan');
  check('one finger pans', pan.view === 'iso' && pan.turn === 0 && pan.zoom === 1 && (pan.center[0] !== start.camera.center[0] || pan.center[1] !== start.camera.center[1]), pan);
  check('two fingers zoom 1.5 times', near(pinched.camera.zoom, 1.5, 0.03) && pinched.camera.turn === 0, pinched.camera);
  check('a twist settles on a quarter turn', cam('twist').turn === 90, cam('twist'));
  check('a tap of two fingers switches the view', cam('two-finger tap').view === 'perspective', cam('two-finger tap'));
  const edge = cam('pan past the edge');
  check('the center stops at the edge of the ground', edge.center.some((v, i) => v === edge.bound[i] || v === edge.bound[i + 2]), edge);
  const home = cam('three-finger tap');
  check('a tap of three fingers goes back to the scene\'s camera', home.view === start.camera.view && home.turn === start.camera.turn
    && near(home.zoom, start.camera.zoom, 1e-5) && home.center.every((v, i) => near(v, start.camera.center[i], 1e-4)), home);
  check('every tap built', end.spawned === 4, steps.map((x) => `${x.name}: ${x.spawned}`));
  const heldUp = end.recorded.find((r) => r.hold === 'up');
  check('a held touch button stays held across steps', heldUp && heldUp.for === 6 && padScrollAfter === padUp[2], { heldUp, padUp, padScrollAfter });
  check('the page neither scrolled nor zoomed', page.scrollY === 0 && page.scale === 1 && page.touchAction === 'none', page);
  check('a drag outside the canvas scrolls the page (so a scroll would be seen)', control.scrollY > 0, control);
  return { phone: PHONE, frame: end.frame, state: end.state, camera: end.camera, camera_text: end.camera_text, recorded: end.recorded,
    steps, checks };
}

// A PNG as the browser writes a screenshot (8 bits, RGB or RGBA, not interlaced), to RGBA bytes.
function rgbaOfPng(base64) {
  const png = Buffer.from(base64, 'base64');
  const parts = [];
  let width = 0, height = 0, channels = 0;
  for (let at = 8; at < png.length;) {
    const length = png.readUInt32BE(at), type = png.toString('latin1', at + 4, at + 8), data = png.subarray(at + 8, at + 8 + length);
    if (type === 'IHDR') {
      [width, height] = [data.readUInt32BE(0), data.readUInt32BE(4)];
      channels = { 2: 3, 6: 4 }[data[9]];
      if (data[8] !== 8 || !channels || data[12] !== 0) throw new Error(`a screenshot this check cannot read: ${data.toString('hex')}`);
    }
    if (type === 'IDAT') parts.push(data);
    at += 12 + length;
  }
  const raw = inflateSync(Buffer.concat(parts));
  const stride = width * channels;
  const rows = Buffer.alloc(height * stride);
  for (let y = 0; y < height; y++) {
    const filter = raw[y * (stride + 1)];
    for (let x = 0; x < stride; x++) {
      const left = x >= channels ? rows[y * stride + x - channels] : 0;
      const up = y > 0 ? rows[(y - 1) * stride + x] : 0;
      const corner = x >= channels && y > 0 ? rows[(y - 1) * stride + x - channels] : 0;
      const paeth = () => {
        const p = left + up - corner, a = Math.abs(p - left), b = Math.abs(p - up), c = Math.abs(p - corner);
        return a <= b && a <= c ? left : b <= c ? up : corner;
      };
      const add = [0, left, up, (left + up) >> 1][filter] ?? paeth();
      rows[y * stride + x] = raw[y * (stride + 1) + 1 + x] + add;
    }
  }
  const rgba = Buffer.alloc(width * height * 4, 255);
  for (let i = 0; i < width * height; i++) rows.copy(rgba, i * 4, i * channels, i * channels + 3);
  return { width, height, rgba };
}

// A replay link left paused (ADR 0024): the page opened at a playtest's end, `?input=<test>&frames=<n>`, as a
// link shares it. What the screen shows is read with a DevTools screenshot, never read back from the page (a
// read-back draws again by itself): on arrival, after the canvas is resized, and after the viewport is resized,
// with the page paused all along. The check's style puts the canvas in the viewport's corner, as wide as the
// viewport, with square corners (the page rounds them), and the viewport is as wide as the frame: one canvas
// pixel per frame pixel on whole pixels, whatever the page's fonts make of the rest, so a screenshot is the frame
// as shown. xtask holds each to the engine's frame: on WebGPU by gpu_check's rule, on the CPU path to
// `rwgpu shot`'s image hash.
const PAUSED_TEST = 'tests/turn_and_build.toml';
const PAUSED_STYLE = 'html, body { overflow: hidden !important; } #screen { position: fixed !important; left: 0 !important; '
  + 'top: 0 !important; width: 100vw !important; border-radius: 0 !important; }';
// Tiny Town's frame is 640 pixels wide.
const PAUSED_VIEW = [640, 800];
const PAUSED_WIDTH = PAUSED_VIEW[0];
const losesDevice = process.env.RWGPU_BROWSER_LOSES_DEVICE === '1';

async function pausedCheck(b, url, path, name, frames) {
  const query = `${QUERY[path] ? QUERY[path] + '&' : '?'}input=${PAUSED_TEST}&frames=${frames}`;
  const tab = await b.open(url + query, { view: PAUSED_VIEW, style: PAUSED_STYLE });
  // A page that failed to start (a file it could not load, say) has no module to ask: say so, as the playtests do.
  if (tab.ready.error) throw new Error(`${name}, ${path}, a replay link left paused: the page failed: ${tab.ready.error}`);
  const ev = (js) => tab.evaluate(js);
  const animationFrames = (n) => ev(`new Promise((ok) => { let k = ${n}; const f = () => (--k > 0 ? requestAnimationFrame(f) : ok(1)); requestAnimationFrame(f); })`);
  const look = async () => JSON.parse(await ev(`(() => { const c = document.getElementById('screen'), r = c.getBoundingClientRect(), p = window.rwgpu, s = p.stats();
    return JSON.stringify({ box: { x: r.left, y: r.top, width: r.width, height: r.height }, path: p.path, fallback: p.fallback, frame: s.frame,
      state: document.getElementById('hash').textContent, note: document.getElementById('note').textContent, animation_frames: p.frames,
      draws: s.draws, shown: s.present.count }); })()`));
  // Until the canvas's width in CSS pixels passes `test` ("=== 480"), then a few animation frames more.
  const settle = async (test) => {
    await ev(`new Promise((ok) => { const t0 = performance.now(); const t = setInterval(() => {
      if (document.getElementById('screen').getBoundingClientRect().width ${test} || performance.now() - t0 > 3000) { clearInterval(t); ok(1); } }, 10); })`);
    await animationFrames(6);
  };
  const rows = [];
  const handedOver = () => ev(`new Promise((ok) => { const t0 = performance.now(); const t = setInterval(() => {
    if (window.rwgpu.path !== 'webgpu' || performance.now() - t0 > 2000) { clearInterval(t); ok(1); } }, 20); })`);
  const shoot = async (stage) => {
    // Where the browser loses the device of a WebGPU canvas (ADR 0024), it does a few animation frames after the
    // canvas first shows a picture, and may say so only when the device is used: give it two seconds; then, still
    // on WebGPU, ask the device for a frame copy, as the playtests do. After a copy the loss cut off, the page
    // must hand the game to the CPU (xtask judges); one that stays on the lost canvas is noted in `lost`.
    let lost = '';
    if (losesDevice && path === 'webgpu') {
      await handedOver();
      if ((await ev('window.rwgpu.path')) === 'webgpu') {
        lost = await tab.evaluate(`window.rwgpu.picture().then(() => '', (e) => String(e && e.message || e).split('\\n')[0])`, 40);
        if (lost) await handedOver();
      }
    }
    const seen = await look();
    const row = { example: name, test: PAUSED_TEST, path, stage, page_path: seen.path, fallback: seen.fallback, frame: seen.frame, state: seen.state };
    if (lost && seen.path === 'webgpu') row.lost = lost;
    const frame = await ev('JSON.stringify(window.rwgpu.geometry().frame)').then(JSON.parse);
    const box = seen.box;
    if (box.width !== frame[0] || box.height !== frame[1] || box.x % 1 || box.y % 1) {
      row.error = `the canvas is laid out at ${box.width} x ${box.height} CSS pixels at (${box.x}, ${box.y}), not at the frame's ${frame.join(' x ')} on whole pixels: the check's viewport no longer fits the page`;
    } else {
      const shot = rgbaOfPng(await tab.screenshot(box));
      let black = 0;
      for (let i = 0; i < shot.rgba.length; i += 4) if (!(shot.rgba[i] | shot.rgba[i + 1] | shot.rgba[i + 2])) black++;
      row.black = black;
      row.pixels = shot.width * shot.height;
      row.picture = `paused__${path}__${name}__${stage}.rgba`;
      writeFileSync(join(out, row.picture), shot.rgba);
      // The page may have handed the game to the CPU while the screenshot was taken: then it is not a WebGPU frame.
      const after = await look();
      if (after.path !== seen.path) row.error = `the page went from ${seen.path} to ${after.path} (${after.fallback}) while the screen was read`;
      else if (seen.path === 'webgpu' && !row.lost) row.frames_line = `${name} ${PAUSED_TEST} ${seen.frame} ${shot.width} ${shot.height} ${row.picture}`;
    }
    rows.push(row);
    log(`  paused, ${stage}: ${seen.path}, frame ${seen.frame}, state ${seen.state}${row.error ? ': ' + row.error : `, ${row.black} of ${row.pixels} pixels black`}${row.lost ? `; the device is lost: ${row.lost}` : ''}`);
  };
  await settle(`=== ${PAUSED_WIDTH}`);
  const before = await look();
  await shoot('arrival');
  await ev(`document.getElementById('screen').style.setProperty('width', '480px', 'important')`);
  await settle('=== 480');
  await ev(`document.getElementById('screen').style.removeProperty('width')`);
  await settle(`=== ${PAUSED_WIDTH}`);
  await shoot('canvas-resized');
  await tab.viewport([1000, 900]);
  await settle(`!== ${PAUSED_WIDTH}`);
  await tab.viewport(PAUSED_VIEW);
  await settle(`=== ${PAUSED_WIDTH}`);
  await shoot('viewport-resized');
  const end = await look();
  await tab.close();
  // What the page did while it was paused, from the first screenshot to the last: four resizes in between. A
  // page that handed the game to the CPU meanwhile counts the CPU's draws from there (`path_before`).
  const cost = { path, path_before: before.path, page_path: end.path, note: end.note, resizes: 4,
    animation_frames: end.animation_frames - before.animation_frames,
    draws: end.draws - before.draws, shown: end.shown - before.shown };
  log(`  paused: ${cost.animation_frames} animation frames, ${cost.draws} frames drawn, ${cost.shown} shown again, ${cost.resizes} resizes`);
  return { rows, cost };
}

async function main() {
  const program = browser();
  if (!program) {
    console.log(JSON.stringify({ browser: null }));
    return;
  }
  // Headless, Chrome gives a WebGPU adapter on GitHub's Windows runner (WARP) only with both of these, and
  // on the Linux runner (SwiftShader) with the first; the fallback adapter (?renderer=software) needs the
  // first too (ADR 0024). RWGPU_BROWSER_FLAGS adds more.
  const flags = ['--enable-unsafe-webgpu', '--ignore-gpu-blocklist',
    ...(process.env.RWGPU_BROWSER_FLAGS || '').split(' ').filter(Boolean)];
  // A profile folder an earlier run could not remove may still be held: what is written here is new anyway.
  try { rmSync(out, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 }); } catch (_) { /* left */ }
  mkdirSync(out, { recursive: true });
  const downloadRaw = new Map();
  const download = WEB_FILES.map((name) => {
    const bytes = readFileSync(join(player, name));
    const gzip = gzipSync(bytes, { level: 9 }).length;
    downloadRaw.set(name, { raw: bytes, gzip });
    return { name, bytes: bytes.length, gzip };
  });
  const result = {
    browser: null, program: basename(program), flags, download,
    bytes: download.reduce((n, f) => n + f.bytes, 0), gzip: download.reduce((n, f) => n + f.gzip, 0),
    paths: {}, measure: {}, served: [], paused: [], paused_cost: [],
  };
  const b = await launch(program, flags);
  result.browser = b.product;
  log(`browser: ${b.product} (${program})`);
  const frames = [];
  try {
    for (const example of examples) {
      const name = basename(example);
      const server = exported ? await serveExported(example) : await serve(example);
      log(server.line);
      for (const path of paths) {
        const tab = await b.open(server.url + QUERY[path]);
        if (tab.ready.error) throw new Error(`${name}, ${path}: the page failed: ${tab.ready.error}`);
        const run = result.paths[path] ||= { adapter: tab.ready.adapter, path: tab.ready.path, fallback: tab.ready.fallback,
          first_frame_ms: [], playtests: [] };
        run.first_frame_ms.push(tab.ready.firstFrameMs);
        log(`${name}, ${path}: ${tab.ready.path === 'webgpu' ? 'WebGPU, ' + tab.ready.adapter : 'CPU reference renderer, ' + tab.ready.fallback}`);
        const tests = JSON.parse(await tab.evaluate(`fetch('project.json').then((r) => r.json()).then((p) => JSON.stringify(p.tests))`));
        for (const test of tests) {
          const r = JSON.parse(await tab.evaluate(`window.rwgpu.play(${JSON.stringify(test)}).then(JSON.stringify)`));
          const row = { example: name, test, path: r.path, fallback: r.fallback, frame: r.frame, state: r.state, image: r.image,
            draws: r.stats.draws };
          // What the GPU drew, or what the 2D canvas shows: RGBA bytes in a file. A picture that does not
          // come back is that playtest's failure, said on its row; the others still run.
          try {
            const bytes = Buffer.from(await tab.evaluate('window.rwgpu.picture()', 40), 'base64');
            row.picture = `${path}__${name}__${basename(test, '.toml')}.rgba`;
            writeFileSync(join(out, row.picture), bytes);
            if (r.path === 'webgpu') frames.push(`${name} ${test} ${r.frame} ${r.width} ${r.height} ${row.picture}`);
          } catch (e) {
            row.error = String(e.message || e).split('\n')[0];
            // A copy can fail before the page hears that the browser lost the device: give it two seconds to.
            const after = JSON.parse(await tab.evaluate(`new Promise((ok) => { const t0 = performance.now();
              const t = setInterval(() => { const p = window.rwgpu; if (p.path !== 'webgpu' || performance.now() - t0 > 2000) {
              clearInterval(t); ok(JSON.stringify({ path: p.path, fallback: p.fallback })); } }, 20); })`, 10));
            row.path_after = after.path;
            row.fallback = after.fallback || row.fallback;
          }
          if (name === 'larkmoor' && test === 'tests/roads.toml') {
            await tab.evaluate(`(${historyCheck})()`);
            log('  history: undo and redo road edits reproduce the city');
          }
          run.playtests.push(row);
          log(`  ${test}: frame ${r.frame}, state ${r.state}, ${r.path}${row.error ? ': ' + row.error : ''}`);
        }
        if (name === 'tiny_town') {
          await tab.evaluate(`(${savesCheck})()`);
          log('  saves: local save and file import preserve state and continuation');
        }
        if (name === 'car_yard' && path === paths[0]) {
          const a = JSON.parse(await tab.evaluate(`JSON.stringify(window.rwgpu.audioProbe('tests/into_the_wall.toml', 300))`));
          result.audio = a;
          const hits = (a.oneShots || []).filter((s) => s.name === 'hit').length;
          log(`  audio: supported=${a.supported}, voices=${a.activeVoices}, pitch=${(a.minPitch ?? 0).toFixed(2)}..${(a.maxPitch ?? 0).toFixed(2)}, hits=${hits}`);
          if (!a.supported || a.activeVoices < 1 || !(a.maxPitch > a.minPitch + 0.25) || hits < 1) {
            throw new Error(`car_yard Web Audio check failed: ${JSON.stringify(a)}`);
          }
        }
        if (touching && name === 'tiny_town' && path === paths[0]) {
          await tabletResume(b, server.url + QUERY[path]);
          result.touch = await touchCheck(b, server.url + QUERY[path]);
          for (const c of result.touch.checks) log(`  touch: ${c.ok ? 'ok' : 'FAILED'}: ${c.name}${c.ok ? '' : ': ' + c.detail}`);
        }
        if (measure && name === 'tiny_town' && path === 'webgpu') {
          const m = result.measure;
          m.realtime = JSON.parse(await tab.evaluate(`window.rwgpu.play('tests/turn_and_build.toml', { realtime: true }).then(JSON.stringify)`));
          m.lost = JSON.parse(await tab.evaluate(`window.rwgpu.playLosing('tests/turn_and_build.toml', 45).then(JSON.stringify)`));
          await tab.close();
          const fresh = await b.open(server.url);
          m.idle = JSON.parse(await fresh.evaluate(`window.rwgpu.live(3000).then(JSON.stringify)`));
          m.turning = JSON.parse(await fresh.evaluate(`window.rwgpu.live(3000, { turn: true }).then(JSON.stringify)`));
          await fresh.close();
        } else {
          await tab.close();
        }
        if (name === 'tiny_town' && (path === 'webgpu' || path === 'cpu')) {
          const played = run.playtests.find((r) => r.test === PAUSED_TEST);
          const p = await pausedCheck(b, server.url, path, name, played ? played.frame : 0);
          result.paused.push(...p.rows);
          result.paused_cost.push(p.cost);
          for (const row of p.rows) if (row.frames_line) frames.push(row.frames_line);
        }
      }
      await server.stop();
      if (server.site) {
        const bad = server.site.answered.filter((a) => a.status !== 200).map((a) => `${a.path} ${a.status}`);
        // The folder's sizes by part, plain and gzip -9: the player's files, then the game's.
        const sizes = { player: { bytes: 0, gzip: 0 }, game: { bytes: 0, gzip: 0 } };
        for (const f of readdirSync(server.folder)) {
          const p = join(server.folder, f);
          if (!statSync(p).isFile()) continue;
          const bytes = readFileSync(p);
          const part = sizes[WEB_FILES.includes(f) ? 'player' : 'game'];
          part.bytes += bytes.length;
          const cached = downloadRaw.get(f);
          part.gzip += cached && bytes.equals(cached.raw) ? cached.gzip : gzipSync(bytes, { level: 9 }).length;
        }
        result.served.push({ example: name, base, requests: server.site.answered.length, bad, unused: server.site.unused(), sizes });
        log(`${name}: ${server.site.answered.length} requests under ${base}${bad.length ? ', not answered: ' + bad.join(', ') : ''}`);
      }
    }
  } finally {
    result.errors = b.events;
    result.notes = b.notes.slice(0, 50);
    await b.close();
  }
  writeFileSync(join(out, 'frames.txt'), frames.join('\n') + '\n');
  console.log(JSON.stringify(result, null, 1));
}

const WEB_FILES = ['index.html', 'player.js', 'rwgpu_web.js', 'rwgpu_web_bg.wasm'];

main().catch((e) => { console.error(`web check: ${e.stack || e}`); process.exit(1); });
