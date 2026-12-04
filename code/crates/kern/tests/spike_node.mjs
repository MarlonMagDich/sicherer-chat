// BA-02 gate: same PQXDH + SPQR round trip in node via the wasm-pack (--target nodejs) output.
// Usage: node crates/kern/tests/spike_node.mjs <pkg-dir>
import { createRequire } from "node:module";
import path from "node:path";

const require = createRequire(import.meta.url);
const kern = require(path.resolve(process.argv[2], "kern.js"));
const ergebnis = kern.spikeRundlauf(Date.now());
if (!ergebnis.startsWith("ok:")) {
  console.error(ergebnis);
  process.exit(1);
}
console.log(`wasm ${ergebnis}`);
