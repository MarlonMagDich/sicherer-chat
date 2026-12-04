// Typed client of the crypto worker. The worker (and the 1.9 MB wasm) is created lazily on
// the first call; every method returns a Promise of the worker's result.
import type { Antwort, Befehl, Befehle } from "./befehle";

export type * from "./typen";

type Offen = { ok: (v: unknown) => void; nein: (e: Error) => void };

let worker: Worker | undefined;
let naechste = 0;
const offen = new Map<number, Offen>();

function holen(): Worker {
  if (!worker) {
    worker = new Worker(new URL("./worker.ts", import.meta.url), { type: "module" });
    worker.onmessage = (e: MessageEvent<Antwort>) => {
      const o = offen.get(e.data.nr);
      if (!o) return;
      offen.delete(e.data.nr);
      if ("fehler" in e.data) o.nein(new Error(e.data.fehler));
      else o.ok(e.data.ergebnis);
    };
    worker.onerror = (e) => {
      for (const o of offen.values()) o.nein(new Error(e.message || "Worker-Fehler"));
      offen.clear();
    };
  }
  return worker;
}

/** Calls `befehl` in the crypto worker. */
export function rufen<B extends Befehl>(
  befehl: B,
  ...args: Parameters<Befehle[B]>
): Promise<ReturnType<Befehle[B]>> {
  const nr = naechste++;
  return new Promise((ok, nein) => {
    offen.set(nr, { ok: ok as (v: unknown) => void, nein });
    holen().postMessage({ nr, befehl, args });
  });
}

/**
 * Terminates the worker: all wasm memory (keys, MLS state) is gone. The next call starts a
 * fresh worker. Used when the app locks.
 */
export function beenden(): void {
  worker?.terminate();
  worker = undefined;
  for (const o of offen.values()) o.nein(new Error("Kern beendet"));
  offen.clear();
}

/** Crypto self-test for the start page. */
export function kernSelbsttest(): Promise<string> {
  return rufen("selbsttest");
}
