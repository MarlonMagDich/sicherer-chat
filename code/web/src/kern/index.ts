// Thin wrapper around the wasm-pack output (`npm run kern` → src/kern/pkg/, not versioned).
// Vite emits kern_bg.wasm as a content-hashed asset; CSP needs 'wasm-unsafe-eval'.
import init, { spikeRundlauf } from "./pkg/kern.js";

let bereit: Promise<unknown> | undefined;

export function kernLaden(): Promise<unknown> {
  bereit ??= init();
  return bereit;
}

export async function kernSelbsttest(): Promise<string> {
  await kernLaden();
  return spikeRundlauf(Date.now());
}
