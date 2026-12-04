// Crypto worker: loads the wasm core once and answers requests from index.ts, so all crypto
// runs off the main thread.
/// <reference lib="webworker" />
import init from "./pkg/kern.js";
import { bearbeiten, type Anfrage } from "./befehle";

const bereit = init();

self.onmessage = async (e: MessageEvent<Anfrage>) => {
  try {
    await bereit;
  } catch (f) {
    self.postMessage({ nr: e.data.nr, fehler: `wasm: ${String(f)}` });
    return;
  }
  self.postMessage(bearbeiten(e.data));
};
