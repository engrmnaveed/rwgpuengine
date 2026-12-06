// `rwgpu test`'s cross-target check (ADR 0034): every playtest of a project
// with game code, in the game's own web module (wasm32) under Node. Prints one
// JSON line per playtest: {"path", "state"} or {"path", "error"}.
// usage: node targets.mjs <module.wasm> <bundle.txt> <tests/a.toml>...
import { readFileSync } from 'node:fs';

const [wasmPath, bundlePath, ...tests] = process.argv.slice(2);
const { instance } = await WebAssembly.instantiate(readFileSync(wasmPath), {});
const w = instance.exports;
if (!w.rwgpu_use_game) {
  console.log(JSON.stringify({ error: 'the module has no game in it (no rwgpu_use_game)' }));
  process.exit(1);
}
w.rwgpu_use_game();
const enc = new TextEncoder();
const dec = new TextDecoder();
function withStr(s, fn) {
  const bytes = enc.encode(s);
  const ptr = w.rwgpu_alloc(bytes.length);
  new Uint8Array(w.memory.buffer, ptr, bytes.length).set(bytes);
  try { return fn(ptr, bytes.length); } finally { w.rwgpu_free(ptr, bytes.length); }
}
const out = () => dec.decode(new Uint8Array(w.memory.buffer, w.rwgpu_out_ptr(), w.rwgpu_out_len()));
if (withStr(readFileSync(bundlePath, 'utf8'), (p, n) => w.rwgpu_set_bundle(p, n)) !== 0) {
  console.log(JSON.stringify({ error: out() }));
  process.exit(1);
}
for (const path of tests) {
  if (withStr('', (sp, sn) => withStr(path, (ip, il) => w.rwgpu_start(sp, sn, ip, il))) !== 0) {
    console.log(JSON.stringify({ path, error: out() }));
    continue;
  }
  w.rwgpu_run_to(w.rwgpu_script_frames());
  w.rwgpu_hash();
  console.log(JSON.stringify({ path, state: out() }));
}
