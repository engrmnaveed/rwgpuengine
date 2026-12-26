// Headless check: run rwgpuengine_web.wasm under Node (V8) and print state and
// image hashes for every playtest of an example, plus render timing.
// usage: node web/check.mjs <wasm> <project dir> [--bench] [--native <rwgpu binary>]
// `cargo xtask wasm-check` (part of `cargo xtask ci`) runs it for every example.
//
// `image` is rwgpu_image_hash. On a build with the paint path (ADR 0018)
// `shown` is the hash of the pixels a page gets from rwgpu_present and
// rwgpu_render, computed here. `--native` runs `rwgpu shot` for the same
// playtest and frame and compares its state hash and its image hash (the
// reference rasterizer's) with the wasm's: the real native-equals-web check.
// `--bench` times rwgpu_render: rasterize + report before ADR 0018, paint
// after. Exits 1 if anything differs.
import assert from 'node:assert/strict';
import { writeFileSync, rmSync, readFileSync, readdirSync, statSync, mkdtempSync } from 'node:fs';
import { join, relative, sep, resolve } from 'node:path';
import { spawnSync } from 'node:child_process';
import { tmpdir } from 'node:os';

const [wasmPath, dir, ...flags] = process.argv.slice(2);
const flag = flags.includes('--bench') ? '--bench' : '';
const native = flags.includes('--native') ? resolve(flags[flags.indexOf('--native') + 1]) : null;
let failed = false;
const { instance } = await WebAssembly.instantiate(readFileSync(wasmPath), {});
const w = instance.exports;
// A game's own module carries its Rust code (ADR 0034): it says so first.
if (w.rwgpu_use_game) w.rwgpu_use_game();
const enc = new TextEncoder();
const dec = new TextDecoder();

function withStr(s, fn) {
  const bytes = enc.encode(s);
  const ptr = w.rwgpu_alloc(bytes.length);
  new Uint8Array(w.memory.buffer, ptr, bytes.length).set(bytes);
  try { return fn(ptr, bytes.length); } finally { w.rwgpu_free(ptr, bytes.length); }
}
const out = () => dec.decode(new Uint8Array(w.memory.buffer, w.rwgpu_out_ptr(), w.rwgpu_out_len()));

// Same walk as Vfs::from_dir: .toml files, skipping hidden folders, target/ and out/.
const files = [];
(function walk(d) {
  for (const name of readdirSync(d).sort()) {
    const p = join(d, name);
    if (statSync(p).isDirectory()) {
      if (name.startsWith('.') || name === 'target' || name === 'out') continue;
      walk(p);
    } else if (name.endsWith('.toml')) {
      files.push([relative(dir, p).split(sep).join('/'), readFileSync(p, 'utf8')]);
    }
  }
})(dir);
files.sort((a, b) => (a[0] < b[0] ? -1 : 1));
let bundle = 'rwgpu-bundle 1\n';
for (const [p, t] of files) bundle += p + '\0' + t + '\0';
if (withStr(bundle, (p, n) => w.rwgpu_set_bundle(p, n)) !== 0) throw new Error(out());

const tests = files.map((f) => f[0]).filter((p) => p.startsWith('tests/'));
for (const t of tests) {
  const status = withStr('', (sp, sn) => withStr(t, (ip, il) => w.rwgpu_start(sp, sn, ip, il)));
  if (status !== 0) { console.log(`${t}: START FAILED ${out()}`); failed = true; continue; }
  const frames = w.rwgpu_script_frames();
  w.rwgpu_run_to(frames);
  w.rwgpu_hash();
  const state = out();
  w.rwgpu_image_hash();
  const image = out();
  let line = `${t.replace('tests/', '').replace('.toml', '')} frames=${frames} state=${state} image=${image}`;
  if (w.rwgpu_present) {
    // FNV-1a 64 of what rwgpu_present / rwgpu_render hand to the page.
    const fnv = (ptr) => {
      const px = new Uint8Array(w.memory.buffer, ptr, w.rwgpu_width() * w.rwgpu_height() * 4);
      let h = 0xcbf29ce484222325n;
      for (const b of px) h = ((h ^ BigInt(b)) * 0x100000001b3n) & 0xffffffffffffffffn;
      return h.toString(16).padStart(16, '0');
    };
    const first = w.rwgpu_present();
    const presented = fnv(w.rwgpu_pixels());
    const again = w.rwgpu_present();
    const rendered = fnv(w.rwgpu_render());
    const ok = first === 1 && again === 0 && presented === image && rendered === image;
    failed ||= !ok;
    line += ` shown=${presented} ${ok ? 'SAME' : 'DIFFERENT'}`;
  }
  if (native) {
    const png = join(mkdtempSync(join(tmpdir(), 'rwgpu-check-')), 'shot.png');
    // A city frame report can exceed Node's 1 MiB default. Match the
    // static export check and distinguish transport errors from hash drift.
    const run = spawnSync(native, ['shot', '--input', t, '--frame', String(frames), '--out', png, '--json'],
      { cwd: dir, maxBuffer: 1 << 26, encoding: 'utf8' });
    if (run.error) throw run.error;
    if (run.status !== 0) throw new Error(`native shot failed for ${t}: ${run.stderr || run.stdout}`);
    const j = JSON.parse(run.stdout);
    const ok = j.state_hash === state && j.image_hash === image;
    failed ||= !ok;
    line += ok ? ' native=EQUAL' : ` native=DIFFERENT (state ${j.state_hash} image ${j.image_hash})`;
  }
  if (flag === '--bench') {
    for (let i = 0; i < 30; i++) w.rwgpu_render();
    const batches = [];
    for (let b = 0; b < 5; b++) {
      const t0 = performance.now();
      for (let i = 0; i < 100; i++) w.rwgpu_render();
      batches.push((performance.now() - t0) / 100);
    }
    batches.sort((a, b) => a - b);
    line += ` render_ms=${batches[2].toFixed(3)} (${w.rwgpu_width()}x${w.rwgpu_height()})`;
  }
  console.log(line);
}
// Larkmoor starts at 06:00. At 08:00 the mayor removes a busy road.
// Cross the target boundary twice and compare every account at midnight.
if (flags.includes('--city-save')) {
  const scratch = mkdtempSync(join(tmpdir(), 'rwgpu-saves-'));
  const morning = join(scratch, 'morning.rwsave');
  const evening = join(scratch, 'evening.rwsave');
  const script = 'tests/reroute.toml';
  const cli = (...args) => {
    const result = spawnSync(native, [...args, '--json'], { cwd: dir, encoding: 'utf8', maxBuffer: 1 << 24 });
    if (result.error) throw result.error;
    assert.equal(result.status, 0, result.stderr || result.stdout);
    return JSON.parse(result.stdout);
  };
  const inspect = (...args) => cli('inspect', '--entity', 'town', ...args);
  const state = () => { w.rwgpu_hash(); return out(); };
  try {
    const saved = cli('run', '--input', script, '--frames', '1201', '--save', morning);
    const header = readFileSync(morning, 'utf8').split('\n');
    // Each game in this workspace currently uses the workspace version.
    assert.ok(header.includes('game_version ' + saved.rwgpu));
    const town = inspect('--load', morning);
    assert.equal(town.frame, 1201);
    assert.ok(town.entities[0].props.driving > 0);
    const load = (file) => withStr(readFileSync(file, 'utf8'), (ptr, len) => w.rwgpu_restore(ptr, len));
    assert.equal(load(morning), 0, out());
    assert.equal(state(), saved.state_hash);
    assert.equal(w.rwgpu_undo(), 0, out());
    assert.notEqual(state(), saved.state_hash);
    assert.equal(w.rwgpu_save(), 0, out());
    writeFileSync(evening, out());
    const redone = cli('run', '--load', evening, '--redo');
    assert.equal(redone.state_hash, saved.state_hash);
    assert.equal(w.rwgpu_redo(), 0, out());
    assert.equal(state(), saved.state_hash);
    w.rwgpu_run_to(7200);
    assert.equal(w.rwgpu_save(), 0, out());
    writeFileSync(evening, out());
    w.rwgpu_run_to(10800);
    const full = inspect('--input', script, '--frame', '10800');
    const resumed = inspect('--load', evening, '--frame', '10800');
    assert.equal(resumed.state_hash, full.state_hash);
    assert.equal(state(), full.state_hash);
    const props = full.entities[0].props;
    assert.equal(props.clock, '00:00');
    assert.equal(props.day, 2);
    assert.ok(props.rerouted > 0);
    assert.deepEqual(resumed.entities[0].props, props);
    w.rwgpu_inspect();
    assert.deepEqual(JSON.parse(out()).entities.find(e => e.name === 'town').props, props);
    console.log('native -> wasm32 -> native at midnight', full.state_hash,
      'money', props.money, 'taxes', props.taxes, 'rerouted', props.rerouted);

    // Use the large, busy town until the last frame allowed in a save.
    // One more step must still run and the previous file must stay usable.
    const end = Number(flags[flags.indexOf('--city-save') + 1]);
    assert.ok(Number.isSafeInteger(end) && end > 36000);
    const last = join(scratch, 'last.rwsave');
    const atLimit = cli('run', '--input', 'tests/town.toml', '--frames', String(end), '--save', last);
    const bytes = readFileSync(last);
    const start = performance.now();
    assert.equal(load(last), 0, out());
    const ms = performance.now() - start;
    assert.equal(w.rwgpu_frame(), end);
    assert.equal(state(), atLimit.state_hash);
    assert.equal(w.rwgpu_save(), 0, out());
    assert.deepEqual(Buffer.from(out()), bytes);
    w.rwgpu_run_to(end + 1);
    assert.equal(w.rwgpu_frame(), end + 1);
    assert.equal(w.rwgpu_save(), 1);
    assert.match(out(), /E0318/);
    const after = spawnSync(native, ['run', '--load', last, '--frames', String(end + 1),
      '--save', last, '--json'], { cwd: dir, encoding: 'utf8' });
    assert.equal(after.status, 1, after.stderr);
    assert.equal(JSON.parse(after.stdout).diagnostics[0].code, 'E0318');
    assert.deepEqual(readFileSync(last), bytes);
    console.log('last checkpoint', end, atLimit.state_hash, bytes.length, 'bytes, wasm32 restore', ms.toFixed(1), 'ms');
  } finally {
    rmSync(scratch, { recursive: true, force: true });
  }
}
if (failed) process.exit(1);
