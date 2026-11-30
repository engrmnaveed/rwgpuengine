// Study spike: the Rapier scenes from the wasm build, under Node. Prints the same `hash` lines
// as the native program (`motion_rapier --hashes`).   node hashes.mjs path/to/motion_rapier.wasm
import { readFileSync } from 'node:fs';

const bytes = readFileSync(process.argv[2]);
const wanted = WebAssembly.Module.imports(new WebAssembly.Module(bytes));
if (wanted.length) console.log(`imports: ${wanted.map((i) => `${i.module}.${i.name}`).join(', ')}`);
const wasm = await WebAssembly.instantiate(bytes, {});
const hex = (v) => BigInt.asUintN(64, v).toString(16).padStart(16, '0');
const STEPS = 10000;
for (const [label, cars, walkers, b] of [['1 car, 1 walker', 1, 1, [6, 5]], ['50 cars, 50 walkers', 50, 50, [6, 5]], ['500 cars, 500 walkers', 500, 500, [12, 10]]]) {
  const t = performance.now();
  const h = wasm.instance.exports.rapier_hash(cars, walkers, b[0], b[1], STEPS);
  const us = (performance.now() - t) * 1000 / STEPS;
  console.log(`hash motion | rapier3d 0.36.1, f32, enhanced-determinism | ${label} | ${STEPS} steps | ${hex(h)}`);
  if (!process.argv.includes('--hashes')) console.log(`time motion | rapier3d 0.36.1 | ${label} | ${us.toFixed(2)} us a step`);
}
