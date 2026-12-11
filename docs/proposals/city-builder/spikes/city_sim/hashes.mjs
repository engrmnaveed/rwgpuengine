// Study spike: the city simulation's scenes from the wasm build, under Node. Prints the same `hash`
// lines as the native program (`city_sim --hashes`), and how long each scene took here.
//   node hashes.mjs path/to/city_sim.wasm [--hashes]
import { readFileSync } from 'node:fs';

const wasm = await WebAssembly.instantiate(readFileSync(process.argv[2]), {});
const { flow_hash, edit_hash, growth_hash, commute_hash } = wasm.instance.exports;
const hashesOnly = process.argv.includes('--hashes');
const hex = (v) => BigInt.asUintN(64, v).toString(16).padStart(16, '0');
const run = (label, f) => {
  const t = performance.now();
  const h = f();
  console.log(`${label} | ${hex(h)}`);
  if (!hashesOnly) console.log(`  (${(performance.now() - t).toFixed(0)} ms in Node)`);
};
run('hash flow    | 16 blocks, 2,000 cars, 3,000 steps    ', () => flow_hash(16, 2000, 3000));
run('hash flow    | 64 blocks, 20,000 cars, 600 steps     ', () => flow_hash(64, 20000, 600));
run('hash edit    | 32 blocks, 5,000 cars, 2,000 steps    ', () => edit_hash(32, 5000, 2000));
run('hash growth  | 64 blocks, 20,000 steps               ', () => growth_hash(64, 20000));
run('hash commute | 32 blocks, 10,000 citizens, cap 4,096, 3,000 steps', () => commute_hash(32, 10000, 4096, 3000));
