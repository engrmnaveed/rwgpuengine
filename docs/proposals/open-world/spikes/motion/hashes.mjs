// Study spike: the movement and traffic scenes from the wasm build, under Node. Prints the same
// `hash` lines as the native program (`motion --hashes`), and what a step costs here.
//   node hashes.mjs path/to/motion.wasm [--hashes]
import { readFileSync } from 'node:fs';

const wasm = await WebAssembly.instantiate(readFileSync(process.argv[2]), {});
const { motion_hash, traffic_hash } = wasm.instance.exports;
const hashesOnly = process.argv.includes('--hashes');
const hex = (v) => BigInt.asUintN(64, v).toString(16).padStart(16, '0');
const STEPS = 10000;
const SCENES = [['1 car, 1 walker', 1, 1, [6, 5]], ['50 cars, 50 walkers', 50, 50, [6, 5]], ['500 cars, 500 walkers', 500, 500, [12, 10]]];
const TRAFFIC = [['district: 120 cars, 300 people', [6, 5], 120, 300], ['ten times: 1,200 cars, 3,000 people', [19, 16], 1200, 3000],
  ['jam: 1,200 cars, 3,000 people in the district', [6, 5], 1200, 3000]];
['fixed Q16.16', 'f32', 'f64'].forEach((name, kind) => {
  for (const [label, cars, walkers, b] of SCENES) {
    const t = performance.now();
    const h = motion_hash(kind, cars, walkers, b[0], b[1], STEPS);
    const us = (performance.now() - t) * 1000 / STEPS;
    console.log(`hash motion | ${name} | ${label} | ${STEPS} steps | ${hex(h)}`);
    if (!hashesOnly) console.log(`time motion | ${name} | ${label} | ${us.toFixed(2)} us a step`);
  }
});
for (const [label, b, cars, people] of TRAFFIC) {
  const t = performance.now();
  const h = traffic_hash(b[0], b[1], cars, people, STEPS);
  const us = (performance.now() - t) * 1000 / STEPS;
  console.log(`hash traffic | fixed Q16.16 | ${label} | ${STEPS} steps | ${hex(h)}`);
  if (!hashesOnly) console.log(`time traffic | fixed Q16.16 | ${label} | ${us.toFixed(2)} us a step`);
}
