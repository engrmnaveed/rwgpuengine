// The project view of rwgpuengine (`cargo xtask site`). Everything on the page
// comes from the repository's files, except what this script reads from
// GitHub's public API in the browser: the open pull requests with the state of
// their checks, the open issues by label, and the last CI run on main. That is
// kept for the life of the tab. When GitHub cannot be read the page says so in
// one line and the rest works as before. Text from GitHub is set as text,
// never as HTML.
(() => {
  'use strict';
  const root = document.documentElement;

  // Light, dark, or the system's choice; remembered where the browser allows.
  const store = {
    get(k) { try { return localStorage.getItem(k); } catch (e) { return null; } },
    set(k, v) { try { if (v) localStorage.setItem(k, v); else localStorage.removeItem(k); } catch (e) { /* not kept */ } },
  };
  const themes = ['', 'light', 'dark'];
  const names = { '': 'Theme: system', light: 'Theme: light', dark: 'Theme: dark' };
  const apply = (t) => {
    if (t) root.setAttribute('data-theme', t); else root.removeAttribute('data-theme');
    const b = document.querySelector('[data-theme-toggle]');
    if (b) b.textContent = names[t];
  };
  apply(store.get('rwgpu-theme') || '');
  const toggle = document.querySelector('[data-theme-toggle]');
  if (toggle) {
    toggle.hidden = false;
    toggle.addEventListener('click', () => {
      const now = root.getAttribute('data-theme') || '';
      const next = themes[(themes.indexOf(now) + 1) % themes.length];
      store.set('rwgpu-theme', next);
      apply(next);
    });
  }

  // The decisions, filtered by who decided.
  const filter = document.querySelector('[data-filter]');
  if (filter) {
    filter.hidden = false;
    filter.addEventListener('click', (ev) => {
      const b = ev.target.closest('button');
      if (!b) return;
      for (const x of filter.querySelectorAll('button')) x.setAttribute('aria-pressed', String(x === b));
      const who = b.dataset.by;
      let shown = 0;
      for (const d of document.querySelectorAll('[data-by]:not(button)')) {
        const on = !who || d.dataset.by === who;
        d.hidden = !on;
        if (on) shown += 1;
      }
      const n = document.querySelector('[data-shown]');
      if (n) n.textContent = `${shown} shown`;
    });
  }

  // GitHub, read in the browser.
  const repo = root.dataset.repo;
  const panels = {
    pulls: document.querySelector('[data-gh="pulls"]'),
    issues: document.querySelector('[data-gh="issues"]'),
    ci: document.querySelector('[data-gh="ci"]'),
  };
  if (!repo || !(panels.pulls || panels.issues || panels.ci)) return;
  const api = `https://api.github.com/repos/${repo}`;
  const note = document.querySelector('[data-gh-note]');

  const cached = (key) => { try { const s = sessionStorage.getItem(key); return s ? JSON.parse(s) : null; } catch (e) { return null; } };
  const keep = (key, value) => { try { sessionStorage.setItem(key, JSON.stringify(value)); } catch (e) { /* not kept */ } };
  const get = async (path) => {
    const key = `gh:${path}`;
    const hit = cached(key);
    if (hit) return hit;
    let r;
    try {
      r = await fetch(api + path, { headers: { Accept: 'application/vnd.github+json' } });
    } catch (e) {
      throw new Error('it could not be reached (offline?)');
    }
    if (r.status === 403 || r.status === 429) throw new Error('the limit on reading without signing in is used up for now');
    if (!r.ok) throw new Error(`it answered ${r.status}`);
    const j = await r.json();
    keep(key, j);
    return j;
  };

  const el = (tag, cls, text) => {
    const e = document.createElement(tag);
    if (cls) e.className = cls;
    if (text !== undefined) e.textContent = text;
    return e;
  };
  const link = (href, text, cls) => {
    const a = el('a', cls, text);
    // Only GitHub's own pages are linked from what GitHub returns.
    if (/^https:\/\/github\.com\//.test(href)) a.href = href;
    a.rel = 'noopener';
    return a;
  };
  const state = (cls, word) => el('span', `state ${cls}`, word);
  const fill = (panel, nodes) => {
    const body = panel.querySelector('[data-gh-body]');
    body.replaceChildren(...nodes);
  };

  const checks = async (sha) => {
    const j = await get(`/commits/${sha}/check-runs?per_page=100`);
    const runs = j.check_runs || [];
    if (!runs.length) return state('s-planned', 'no checks');
    const failed = runs.filter((c) => ['failure', 'timed_out', 'cancelled', 'action_required', 'startup_failure'].includes(c.conclusion)).length;
    const running = runs.filter((c) => c.status !== 'completed').length;
    if (failed) return state('s-bad', `${failed} of ${runs.length} checks failing`);
    if (running) return state('s-active', `checks running, ${runs.length - running} of ${runs.length} done`);
    return state('s-done', `${runs.length} checks passing`);
  };

  const pulls = async () => {
    const list = await get('/pulls?state=open&per_page=30');
    const count = panels.pulls.querySelector('[data-gh-count]');
    if (count) count.textContent = String(list.length);
    if (!list.length) return fill(panels.pulls, [el('p', 'gh-note', 'No pull request is open.')]);
    const ul = el('ul', 'gh-list');
    const items = list.map((p) => {
      const li = el('li');
      const left = el('span');
      left.append(el('span', 'num', `#${p.number}`), link(p.html_url, p.title));
      if (p.draft) left.append(' ', el('span', 'tag', 'draft'));
      const right = el('span');
      right.append(el('span', 'state s-planned', 'reading checks'));
      li.append(left, right);
      ul.append(li);
      return { p, right };
    });
    fill(panels.pulls, [ul]);
    for (const { p, right } of items) {
      try { right.replaceChildren(await checks(p.head.sha)); } catch (e) { right.replaceChildren(el('span', 'state s-planned', 'checks not read')); }
    }
  };

  const issues = async () => {
    const all = (await get('/issues?state=open&per_page=100')).filter((i) => !i.pull_request);
    const count = panels.issues.querySelector('[data-gh-count]');
    if (count) count.textContent = String(all.length);
    if (!all.length) return fill(panels.issues, [el('p', 'gh-note', 'No issue is open.')]);
    const by = new Map();
    for (const i of all) {
      const names = (i.labels || []).map((l) => (typeof l === 'string' ? l : l.name)).filter(Boolean);
      for (const n of names.length ? names : ['no label']) by.set(n, (by.get(n) || 0) + 1);
    }
    const rows = el('div', 'labels');
    const max = Math.max(...by.values());
    for (const [name, n] of [...by.entries()].sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0]))) {
      const row = el('div', 'row');
      const bar = el('span', 'bar');
      const i = el('i');
      i.style.width = `${Math.round((100 * n) / max)}%`;
      bar.append(i);
      row.append(el('span', '', name), bar, el('b', '', String(n)));
      rows.append(row);
    }
    const ul = el('ul', 'gh-list');
    for (const i of all.slice(0, 8)) {
      const li = el('li');
      const left = el('span');
      left.append(el('span', 'num', `#${i.number}`), link(i.html_url, i.title));
      li.append(left);
      ul.append(li);
    }
    fill(panels.issues, [rows, ul]);
  };

  const ci = async () => {
    const j = await get('/actions/workflows/ci.yml/runs?branch=main&per_page=1');
    const run = (j.workflow_runs || [])[0];
    if (!run) return fill(panels.ci, [el('p', 'gh-note', 'No run on main yet.')]);
    let s;
    if (run.status !== 'completed') s = state('s-active', 'running');
    else if (run.conclusion === 'success') s = state('s-done', 'passed');
    else s = state('s-bad', run.conclusion || 'failed');
    const p = el('p');
    p.append(s, ' ', link(run.html_url, `run ${run.run_number}`), ` on ${String(run.head_sha).slice(0, 7)}, ${String(run.created_at).slice(0, 10)}`);
    const t = el('p', 'gh-note', run.display_title || '');
    fill(panels.ci, [p, t]);
  };

  const failures = [];
  const guard = (name, f) => f().catch((e) => {
    failures.push(e.message);
    const panel = panels[name];
    fill(panel, [el('p', 'gh-note', 'Not read: see the line above.')]);
  });
  Promise.all([
    panels.pulls && guard('pulls', pulls),
    panels.issues && guard('issues', issues),
    panels.ci && guard('ci', ci),
  ]).then(() => {
    if (!note) return;
    if (failures.length) {
      note.textContent = `GitHub could not be read: ${failures[0]}. Everything else on this page comes from the repository and is shown as built.`;
      note.classList.add('bad');
    } else {
      note.textContent = 'Read from GitHub just now; kept until this tab closes.';
    }
  });
})();
