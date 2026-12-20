// Prove the project view (and the site's cross-links) in a real headless
// Chromium browser from a plain static host (ADR 0025, Q19, Q24).
//
//   node web/site-check.mjs --dir <pages-folder> --base </rwgpuengine/> [--subdir project] [--browser <program>]
//
// Serves <pages-folder> via web/static-host.mjs under --base, walks every
// .html file inside <pages-folder>/<subdir>, opens each in headless Chrome
// over the DevTools pipe, and verifies:
//   - every page loads cleanly with zero JS exceptions or console errors;
//   - every stylesheet and image loads, and every non-https address in the DOM
//     is relative (never starting with `/`);
//   - every local request stays under --base and returns HTTP 200;
//   - no external request goes to any host other than api.github.com (intercepted
//     and fulfilled locally so the check is offline and deterministic);
//   - every relative cross-link between Tiny Town, River Town, Lantern Quarter,
//     Larkmoor and the project view resolves under --base to HTTP 200.
import { spawn, spawnSync } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, readdirSync, rmSync, statSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { host } from './static-host.mjs';

const argv = process.argv.slice(2);
const opt = (name, dflt) => { const i = argv.indexOf(name); return i >= 0 ? argv.splice(i, 2)[1] : dflt; };
const dirArg = opt('--dir');
if (!dirArg) { console.error('usage: node web/site-check.mjs --dir <folder> --base </path/> [--subdir project]'); process.exit(2); }
const dir = resolve(dirArg);
const base = opt('--base', '/');
const subdir = opt('--subdir', 'project').replace(/^\/+|\/+$/g, '');
const out = resolve(opt('--out', join(dir, '..', 'site-check-tmp')));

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

function walkHtml(root, prefix = '') {
  const out = [];
  for (const name of readdirSync(root).sort()) {
    const full = join(root, name);
    const rel = prefix ? `${prefix}/${name}` : name;
    if (statSync(full).isDirectory()) out.push(...walkHtml(full, rel));
    else if (name.endsWith('.html')) out.push(rel);
  }
  return out;
}

async function launch(program) {
  mkdirSync(out, { recursive: true });
  const profile = mkdtempSync(join(out, 'profile-'));
  const args = ['--headless', '--remote-debugging-pipe', `--user-data-dir=${profile}`, '--no-first-run',
    '--no-default-browser-check', '--use-mock-keychain', '--password-store=basic', '--mute-audio', 'about:blank'];
  const child = spawn(program, args, { stdio: ['ignore', 'ignore', 'pipe', 'pipe', 'pipe'] });
  let stderr = '';
  child.stderr.on('data', (d) => { stderr = (stderr + d).slice(-4000); });
  const [w, r] = [child.stdio[3], child.stdio[4]];
  w.on('error', () => {});
  r.on('error', () => {});
  const waiting = new Map();
  const listeners = new Map();
  let id = 0, buf = '';
  const send = (method, params = {}, sessionId) => new Promise((ok, no) => {
    waiting.set(++id, [ok, no]);
    w.write(JSON.stringify({ id, method, params, ...(sessionId ? { sessionId } : {}) }) + '\0');
  });
  const on = (method, fn) => {
    if (!listeners.has(method)) listeners.set(method, []);
    listeners.get(method).push(fn);
  };
  r.on('data', (d) => {
    buf += d;
    for (let i; (i = buf.indexOf('\0')) >= 0; buf = buf.slice(i + 1)) {
      const m = JSON.parse(buf.slice(0, i));
      if (m.method && listeners.has(m.method)) {
        for (const fn of listeners.get(m.method)) fn(m.params, m.sessionId);
      }
      const p = waiting.get(m.id);
      if (p) { waiting.delete(m.id); m.error ? p[1](new Error(`${m.error.message}`)) : p[0](m.result); }
    }
  });
  const exited = new Promise((ok) => child.on('exit', ok));
  const { product } = await send('Browser.getVersion');
  return {
    product,
    send,
    on,
    stderr: () => stderr,
    async close() {
      try { await send('Browser.close'); } catch { child.kill(); }
      await Promise.race([exited, new Promise((ok) => setTimeout(() => { child.kill(); ok(); }, 3000))]);
      rmSync(profile, { recursive: true, force: true });
      try { rmSync(out, { recursive: true, force: true }); } catch {}
    },
  };
}

const program = browser();
if (!program) {
  console.error('no Chromium browser was found (set RWGPU_BROWSER)');
  process.exit(1);
}

const projectDir = join(dir, subdir);
const pages = walkHtml(projectDir);
if (!pages.length) {
  console.error(`no HTML pages found under ${projectDir}`);
  process.exit(1);
}

// An independent list of the advertised public paths. Verify the destination
// of each named link, including links on deeply nested project pages.
const games = [
  ['Tiny Town', ''],
  ['River Town', 'river-town/'],
  ['Lantern Quarter', 'lantern-quarter/'],
  ['Larkmoor', 'larkmoor/'],
];
const t0 = Date.now();
const site = await host(dir, base);
const chrome = await launch(program);
const externalHosts = new Set();
const badExternal = [];
const pageErrors = [];

try {
  const { targetId } = await chrome.send('Target.createTarget', { url: 'about:blank' });
  const { sessionId } = await chrome.send('Target.attachToTarget', { targetId, flatten: true });
  await chrome.send('Page.enable', {}, sessionId);
  await chrome.send('Runtime.enable', {}, sessionId);
  await chrome.send('Fetch.enable', { patterns: [{ urlPattern: 'http://*' }, { urlPattern: 'https://*' }] }, sessionId);

  let currentPage = '';
  chrome.on('Runtime.exceptionThrown', (params) => {
    pageErrors.push(`${currentPage}: exception: ${params.exceptionDetails.exception?.description || params.exceptionDetails.text}`);
  });
  chrome.on('Runtime.consoleAPICalled', (params) => {
    if (params.type === 'error') {
      pageErrors.push(`${currentPage}: console.error: ${params.args.map((a) => a.value ?? a.description).join(' ')}`);
    }
  });
  chrome.on('Fetch.requestPaused', async (params) => {
    const reqUrl = params.request.url;
    try {
      const u = new URL(reqUrl);
      if (u.protocol === 'data:' || u.origin === site.origin) {
        await chrome.send('Fetch.continueRequest', { requestId: params.requestId }, sessionId);
      } else if (u.protocol === 'https:' && u.hostname === 'api.github.com') {
        externalHosts.add(u.hostname);
        const body = u.pathname.includes('/actions/workflows/') ? '{"workflow_runs":[]}' : '[]';
        await chrome.send('Fetch.fulfillRequest', {
          requestId: params.requestId,
          responseCode: 200,
          responseHeaders: [
            { name: 'content-type', value: 'application/json' },
            { name: 'access-control-allow-origin', value: '*' },
          ],
          body: Buffer.from(body).toString('base64'),
        }, sessionId);
      } else {
        externalHosts.add(u.hostname || reqUrl);
        badExternal.push(`${currentPage}: disallowed external request ${reqUrl}`);
        await chrome.send('Fetch.failRequest', { requestId: params.requestId, errorReason: 'BlockedByClient' }, sessionId);
      }
    } catch {
      try { await chrome.send('Fetch.continueRequest', { requestId: params.requestId }, sessionId); } catch {}
    }
  });

  let loadResolve = null;
  chrome.on('Page.loadEventFired', () => {
    if (loadResolve) { const r = loadResolve; loadResolve = null; r(); }
  });

  const navigate = async (url) => {
    const loaded = new Promise((ok, no) => {
      const timer = setTimeout(() => { loadResolve = null; no(new Error(`timeout loading ${url}`)); }, 30000);
      loadResolve = () => { clearTimeout(timer); ok(); };
    });
    await chrome.send('Page.navigate', { url }, sessionId);
    await loaded;
  };

  const evalJson = async (expression) => {
    const res = await chrome.send('Runtime.evaluate', { expression, awaitPromise: true, returnByValue: true }, sessionId);
    if (res.exceptionDetails) throw new Error(res.exceptionDetails.exception?.description || res.exceptionDetails.text);
    return JSON.parse(res.result.value);
  };

  for (const rel of pages) {
    currentPage = `${subdir}/${rel}`;
    const url = `${site.url}${subdir}/${rel}`;
    await navigate(url);
    const info = await evalJson(`(async () => {
      if (document.querySelector('[data-gh-note]')) {
        await new Promise((ok) => {
          const t0 = Date.now();
          const poll = () => {
            const note = document.querySelector('[data-gh-note]');
            if ((note && note.textContent && note.textContent.trim().length > 0) || Date.now() - t0 > 5000) ok();
            else setTimeout(poll, 20);
          };
          poll();
        });
      }
      const badAttrs = [];
      for (const el of document.querySelectorAll('[href],[src]')) {
        const tag = el.tagName.toLowerCase();
        const attr = el.hasAttribute('href') ? 'href' : 'src';
        const raw = el.getAttribute(attr) || '';
        if (!raw || raw.startsWith('#') || raw.startsWith('data:') || raw.startsWith('mailto:')) continue;
        if (raw.startsWith('/')) badAttrs.push(tag + ' ' + attr + '=' + raw);
        if (raw.includes('://') || raw.startsWith('//')) {
          if (tag !== 'a') badAttrs.push('external load ' + tag + ' ' + attr + '=' + raw);
        }
      }
      for (const i of document.querySelectorAll('img')) {
        if (i.loading === 'lazy') i.loading = 'eager';
        if (!i.complete) await new Promise((ok) => { i.addEventListener('load', ok, { once: true }); i.addEventListener('error', ok, { once: true }); });
        try { await i.decode(); } catch {}
      }
      const brokenImgs = [...document.querySelectorAll('img')].filter((i) => !i.complete || i.naturalWidth === 0).map((i) => i.getAttribute('src'));
      const main = document.querySelector('main');
      const navLinks = [...document.querySelectorAll('header nav a')].map((a) => ({ text: a.textContent.trim(), href: a.getAttribute('href'), resolved: a.href }));
      return JSON.stringify({
        hasMain: Boolean(main && main.textContent.trim().length > 0),
        sheets: document.styleSheets.length,
        badAttrs,
        brokenImgs,
        navLinks,
      });
    })()`);

    if (!info.hasMain) pageErrors.push(`${currentPage}: missing or empty <main>`);
    if (info.sheets < 1) pageErrors.push(`${currentPage}: no stylesheet loaded`);
    for (const a of info.badAttrs) pageErrors.push(`${currentPage}: ${a}`);
    for (const img of info.brokenImgs) pageErrors.push(`${currentPage}: broken image ${img}`);

    // Every page of project/ links back to the four games with relative paths that stay under base.
    for (const [expectedGame, path] of games) {
      const link = info.navLinks.find((l) => l.text === expectedGame);
      if (!link) {
        pageErrors.push(`${currentPage}: missing link to ${expectedGame}`);
      } else {
        const u = new URL(link.resolved);
        if (u.href !== site.url + path) {
          pageErrors.push(`${currentPage}: link to ${expectedGame} should resolve to ${base}${path}, got ${link.resolved}`);
        }
      }
    }
  }

  // Verify the relative cross-links on each game's index.html resolve to HTTP 200 under base.
  const destinations = [...games, ['Project', `${subdir}/`]];
  for (const [, here] of games) {
    currentPage = `${here}index.html`;
    const url = site.url + currentPage;
    const res = await fetch(url);
    if (res.status !== 200) {
      pageErrors.push(`${currentPage}: status ${res.status}`);
      continue;
    }
    const html = await res.text();
    for (const [title, path] of destinations) {
      if (path === here) continue;
      const href = (here ? '../' : '') + path;
      if (!html.includes(`href="${href}">${title}</a>`)) {
        pageErrors.push(`${currentPage}: missing relative link to ${title} at ${href}`);
        continue;
      }
      const target = new URL(href, url);
      if (target.href !== site.url + path) {
        pageErrors.push(`${currentPage}: link to ${title} resolves to ${target.href}`);
        continue;
      }
      const tr = await fetch(target);
      if (tr.status !== 200) pageErrors.push(`${currentPage}: link ${href} -> ${target.pathname} returned ${tr.status}`);
    }
  }
} finally {
  await chrome.close();
  await site.close();
}

const badLocal = site.answered.filter((a) => a.status !== 200 || !a.path.startsWith(base));
const failures = [
  ...badLocal.map((a) => `local request ${a.path} returned ${a.status} (must be 200 under ${base})`),
  ...badExternal,
  ...pageErrors,
];
if (failures.length) {
  for (const f of failures.slice(0, 30)) console.error(`FAIL: ${f}`);
  if (failures.length > 30) console.error(`... and ${failures.length - 30} more`);
  process.exit(1);
}

const hosts = [...externalHosts].sort();
console.log(
  `project view under ${base}${subdir}/: ${pages.length} pages loaded in ${chrome.product}, `
  + `${site.answered.length} local requests all 200 under ${base}, `
  + `external hosts: ${hosts.length ? hosts.join(', ') : 'none'}, `
  + `${Date.now() - t0} ms`,
);
