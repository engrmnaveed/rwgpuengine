// Shared by both browser players. The engine owns validation and all history.
// The page stores the same text that the native player reads and writes.
'use strict';

function rwgpuSaves(project, api) {
  const el = (id) => document.getElementById(id);
  // The explicit --wasm override may name a player built before saves.
  if (!api.history) {
    el('save-menu').hidden = true;
    return { reset() {}, live() {}, tick() {} };
  }
  const panel = el('saves');
  const status = el('save-status');
  const report = (text) => { status.textContent = text; };
  const path = (location.pathname || '').replace(/index\.html$/, '');
  const key = 'rwgpu:' + JSON.stringify([path, project.template, project.name]);
  const manual = key + ':manual', auto = key + ':auto';
  const interval = 20000;
  let epoch = 0, replay = true, armed = false, next = 0, previous = null;
  let storageOK = false, hasManual = false, savedFrame = null;

  function buttons() {
    const history = api.history();
    el('undo').disabled = !(history & 1);
    el('redo').disabled = !(history & 2);
    el('save-local').disabled = replay || !storageOK;
    el('load-local').disabled = !hasManual;
    el('resume-save').disabled = previous === null;
    el('adopt-save').hidden = replay || !storageOK || previous === null || armed;
    el('save-menu').textContent = previous === null ? 'Save & undo' : 'Resume / saves';
    el('save-info').textContent = !storageOK ? 'Browser storage unavailable. Use a save file.'
      : replay ? 'Replay. Automatic and manual browser saves are off.'
      : previous !== null && !armed ? 'An autosave is protected. Resume it or explicitly replace it.'
      : 'Live play autosaves every 20 seconds in this browser. Your manual save stays separate.';
  }

  function refresh() {
    try {
      const current = localStorage.getItem(auto);
      if (previous !== current) armed = false;
      previous = current;
      hasManual = localStorage.getItem(manual) !== null;
      storageOK = true;
    } catch (_) {
      storageOK = armed = false;
    }
    buttons();
  }

  function reset(isReplay) {
    epoch++;
    replay = isReplay;
    armed = false;
    next = 0;
    savedFrame = null;
    report('');
    refresh();
  }

  function engineError() {
    const text = api.out();
    api.problems(text);
    const info = JSON.parse(text);
    const d = info.diagnostics?.[0];
    report(d ? `[${d.code}] ${d.message}` : info.error || 'The game could not be saved or loaded.');
  }

  function write(slot) {
    if (replay) return;
    try {
      // Another tab may have advanced the same game. Leave its save intact.
      if (slot === auto && localStorage.getItem(auto) !== previous) {
        refresh();
        report('Another tab changed the autosave. Resume it or save to a file.');
        return;
      }
      if (!api.save()) { armed = false; buttons(); engineError(); return; }
      const text = api.out();
      localStorage.setItem(slot, text);
      if (slot === auto) {
        previous = text;
        savedFrame = api.frame();
        armed = true;
        next = performance.now() + interval;
        report('Autosaved.');
      } else {
        hasManual = true;
        report('Saved in this browser.');
      }
      buttons();
    } catch (_) {
      // Never clear an old slot to try to make room for a new one.
      armed = false;
      refresh();
      report('Could not save in this browser. Download a file to keep your progress.');
    }
  }

  function replace(action, text, resume = false) {
    if (!api[action](text)) { engineError(); return; }
    const info = JSON.parse(api.out());
    epoch++;
    replay = !!info.input;
    if (action === 'restore') armed = !replay && resume && text === previous;
    savedFrame = armed && resume ? api.frame() : null;
    next = performance.now() + interval;
    api.problems('');
    el('scene').value = info.scene;
    el('input').value = info.input;
    for (const b of document.querySelectorAll('.pad button')) b.classList.remove('down');
    api.restored();
    buttons();
    panel.close();
    el('note').textContent = action === 'undo' ? 'Construction undone' : action === 'redo' ? 'Construction redone' : 'Loaded · paused';
  }

  el('save-menu').onclick = () => {
    api.pause();
    refresh();
    panel.showModal();
  };
  el('close-saves').onclick = () => panel.close();
  el('save-local').onclick = () => write(manual);
  el('adopt-save').onclick = () => write(auto);
  for (const [id, slot] of [['load-local', manual], ['resume-save', auto]]) {
    el(id).onclick = () => {
      let text;
      try { text = localStorage.getItem(slot); }
      catch (_) { report('The browser could not read your save.'); return; }
      if (text === null) { refresh(); report('No browser save found.'); return; }
      replace('restore', text, slot === auto);
    };
  }
  el('undo').onclick = () => replace('undo');
  el('redo').onclick = () => replace('redo');
  el('save-file').onclick = () => {
    if (!api.save()) { engineError(); return; }
    const file = new Blob([api.out()], { type: 'application/octet-stream' });
    const link = document.createElement('a');
    link.download = (project.name || 'game').replace(/[^a-zA-Z0-9_-]/g, '_') + '.rwsave';
    link.href = URL.createObjectURL(file);
    link.click();
    setTimeout(() => URL.revokeObjectURL(link.href), 1000);
    report('Download requested.');
  };
  const picker = el('save-picker');
  el('open-file').onclick = () => picker.click();
  picker.onchange = async () => {
    const file = picker.files[0];
    picker.value = '';
    if (!file) return;
    const limit = api.limit();
    if (file.size > limit) { report(`Save files must be at most ${limit} bytes.`); return; }
    const request = ++epoch;
    let text;
    try { text = new TextDecoder('utf-8', { fatal: true }).decode(await file.arrayBuffer()); }
    catch (_) { if (request === epoch) report('Could not read this UTF-8 save file.'); return; }
    if (request === epoch && panel.open) replace('restore', text);
  };
  panel.onclose = () => { if (!panel.open) epoch++; };

  // Neither URL playbacks nor a fresh page write anything on their own.
  // Only genuine gameplay input arms a new, empty slot.
  const flush = () => {
    if (!armed) return;
    if (api.frame() === savedFrame) next = performance.now() + interval;
    else write(auto);
  };
  addEventListener('pagehide', flush);
  document.addEventListener?.('visibilitychange', () => { if (document.hidden) flush(); });
  addEventListener('storage', (e) => { if (!e.key || e.key === manual || e.key === auto) refresh(); });
  return {
    reset,
    live() {
      savedFrame = null; // a camera move can change a paused game
      if (!armed && !replay && storageOK && previous === null) {
        armed = true;
        next = performance.now() + interval;
      }
    },
    tick(now) { if (armed && now >= next) flush(); },
  };
}
