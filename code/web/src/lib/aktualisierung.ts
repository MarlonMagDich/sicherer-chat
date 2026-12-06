// Page side of signed updates (BA-10): registers the service worker (web only – the native
// apps rely on store signing) and talks to it. The worker verifies and stages; this module only
// asks and, after the user confirmed, tells it to activate and reloads.
import { erkennen } from "../plattform";
import type { Pruefung } from "../sw/versionen";

export type { Pruefung };

export interface Stand {
  aktiv?: string;
  notizen?: string[];
  bereit?: string;
}

/** Whether this build uses the pinning service worker (production web build, not native). */
export function swAktiv(nativ = erkennen().nativ): boolean {
  return import.meta.env.PROD && !nativ && typeof navigator !== "undefined" && "serviceWorker" in navigator;
}

export function registrieren(): void {
  if (swAktiv()) void navigator.serviceWorker.register("/sw.js", { scope: "/" });
}

async function auftrag<T>(art: "pruefen" | "aktivieren" | "status"): Promise<T> {
  const reg = await navigator.serviceWorker.ready;
  const sw = reg.active;
  if (!sw) throw new Error("no active service worker");
  const kanal = new MessageChannel();
  const antwort = new Promise<T>((ok) => {
    kanal.port1.onmessage = (e) => ok(e.data as T);
  });
  sw.postMessage({ art }, [kanal.port2]);
  return antwort;
}

/** Asks the worker to fetch and verify the server's manifest. */
export const pruefen = (): Promise<Pruefung> => auftrag<Pruefung>("pruefen");

export const stand = (): Promise<Stand> => auftrag<Stand>("status");

/** Activates the staged version and reloads the page into it. */
export async function aktivieren(): Promise<boolean> {
  const r = await auftrag<{ aktiviert: boolean }>("aktivieren");
  if (r.aktiviert) location.reload();
  return r.aktiviert;
}
