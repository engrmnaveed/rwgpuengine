// Study spike: runs the frame spike's page in a headless Chrome on WebGPU and prints what it
// measured. Node only; the browser is driven over the DevTools protocol on a pipe, with a
// profile folder of its own that is removed afterwards.
//
//   node run.mjs [OUT_DIR]            RWGPU_BROWSER names the browser; SPIKE_SIZES the sizes
//
// It serves this folder (index.html and pkg/, made by wasm-bindgen) from 127.0.0.1.
import { spawn } from 'node:child_process';
import { createServer } from 'node:http';
import { existsSync, mkdtempSync, readFileSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { dirname, extname, join, normalize } from 'node:path';
import { tmpdir } from 'node:os';
import { fileURLToPath } from 'node:url';
import { gzipSync } from 'node:zlib';

const here = dirname(fileURLToPath(import.meta.url));
const outDir = process.argv[2] || '.';
const types = { '.html': 'text/html', '.js': 'text/javascript', '.wasm': 'application/wasm' };
const server = createServer((req, res) => {
  const path = normalize(join(here, new URL(req.url, 'http://x').pathname.replace(/\/$/, '/index.html')));
  if (!path.startsWith(here) || !existsSync(path)) { res.writeHead(404); res.end(); return; }
  res.writeHead(200, { 'content-type': types[extname(path)] || 'application/octet-stream' });
  res.end(readFileSync(path));
});
await new Promise((ok) => server.listen(0, '127.0.0.1', ok));
const sizes = process.env.SPIKE_SIZES || '1280x720,1920x1080';
const url = `http://127.0.0.1:${server.address().port}/?sizes=${sizes}`;

for (const f of ['pkg/frame_bg.wasm', 'pkg/frame.js']) {
  const b = readFileSync(join(here, f));
  console.log(`download | ${f} | ${statSync(join(here, f)).size} bytes | ${gzipSync(b, { level: 9 }).length} gzipped`);
}

const browser = process.env.RWGPU_BROWSER || {
  darwin: '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome',
  win32: 'C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe',
  linux: 'google-chrome',
}[process.platform];
const profile = mkdtempSync(join(tmpdir(), 'frame-spike-'));
const flags = (process.env.SPIKE_FLAGS || '--enable-unsafe-webgpu --ignore-gpu-blocklist').split(' ').filter(Boolean);
const child = spawn(browser, ['--headless', '--remote-debugging-pipe', `--user-data-dir=${profile}`, '--no-first-run', '--no-default-browser-check',
  '--use-mock-keychain', '--password-store=basic', '--mute-audio', ...flags, 'about:blank'], { stdio: ['ignore', 'ignore', 'ignore', 'pipe', 'pipe'] });
const [w, r] = [child.stdio[3], child.stdio[4]];
w.on('error', () => {});
r.on('error', () => {});
const waiting = new Map();
let id = 0, buf = '';
r.on('data', (d) => {
  buf += d;
  for (let i; (i = buf.indexOf('\0')) >= 0; buf = buf.slice(i + 1)) {
    const m = JSON.parse(buf.slice(0, i));
    const p = waiting.get(m.id);
    if (p) { waiting.delete(m.id); m.error ? p[1](new Error(JSON.stringify(m.error))) : p[0](m.result); }
  }
});
const send = (method, params = {}, sessionId) => new Promise((ok, no) => {
  waiting.set(++id, [ok, no]);
  w.write(JSON.stringify({ id, method, params, ...(sessionId ? { sessionId } : {}) }) + '\0');
});
let code = 0;
try {
  const { product } = await send('Browser.getVersion');
  console.log(`browser | ${product}`);
  const { targetId } = await send('Target.createTarget', { url: 'about:blank' });
  const { sessionId } = await send('Target.attachToTarget', { targetId, flatten: true });
  await send('Page.navigate', { url }, sessionId);
  const value = async (expression) => (await send('Runtime.evaluate', { expression, awaitPromise: true, returnByValue: true }, sessionId)).result.value;
  const limit = Number(process.env.SPIKE_TIMEOUT_S || 600) * 1000;
  const done = await Promise.race([
    value('new Promise((ok) => { const t = setInterval(() => { if (window.done) { clearInterval(t); ok(true); } }, 50); })'),
    new Promise((ok) => setTimeout(() => ok(false), limit)),
  ]);
  if (!done) console.log(`no answer in ${limit / 1000} s; the page says: ${await value('document.getElementById("out").textContent')}`);
  const error = await value('window.error || ""');
  if (error) { console.log(`error | ${error}`); code = 1; }
  for (const block of JSON.parse(await value('JSON.stringify(window.results || [])'))) console.log(block.trimEnd());
  const frame = await value('window.frame || ""');
  if (frame) {
    writeFileSync(join(outDir, 'web-street-day.rgba'), Buffer.from(frame, 'base64'));
    console.log(`wrote ${join(outDir, 'web-street-day.rgba')}`);
  }
} catch (e) {
  console.log(`error | ${e.message}`);
  code = 1;
}
child.kill();
await new Promise((ok) => { if (child.exitCode !== null) return ok(); const t = setTimeout(ok, 5000); child.on('exit', () => { clearTimeout(t); ok(); }); });
if (child.exitCode === null) child.kill('SIGKILL');
try { rmSync(profile, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 }); } catch (_) { /* a temporary folder left behind is fine */ }
server.closeAllConnections();
server.close();
process.exit(code);
