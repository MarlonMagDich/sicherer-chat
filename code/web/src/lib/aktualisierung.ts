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
  /** SHA-256 (hex) of the pinned manifest as signed – compare with /versionen.json. */
  manifest?: string;
}

/** Entry of the published version list (/versionen.json, werkzeuge/release.mjs). */
export interface Veroeffentlicht {
  version: string;
  datum: string;
  commit: string;
  manifest: string;
  notizen: string[];
  release: string;
}

/** GitHub repository of the releases (werkzeuge/release.mjs `REPO`). */
export const REPO = "MarlonMagDich/sicherer-chat";

/**
 * Release link from /versionen.json, only if it points to this repository's GitHub releases
 * (PC-08: the list comes from the server, which must not send users elsewhere).
 */
export function releaseLink(url: unknown): string | undefined {
  if (typeof url !== "string") return undefined;
  let u: URL;
  try {
    u = new URL(url);
  } catch {
    return undefined;
  }
  const gut =
    u.protocol === "https:" &&
    u.host === "github.com" &&
    !u.username &&
    !u.password &&
    u.pathname.startsWith(`/${REPO}/releases/`) &&
    !u.pathname.includes("..");
  return gut ? u.href : undefined;
}

export async function veroeffentlicht(): Promise<Veroeffentlicht[]> {
  const r = await fetch("/versionen.json", { cache: "no-store" });
  if (!r.ok) throw new Error(`versionen ${r.status}`);
  return versionslisteLesen(await r.json());
}

/** Keeps only well-formed entries of /versionen.json (server-provided, PC-08). */
export function versionslisteLesen(roh: unknown): Veroeffentlicht[] {
  if (!Array.isArray(roh)) return [];
  const text = (x: unknown): x is string => typeof x === "string" && x.length <= 200;
  return roh.filter(
    (v): v is Veroeffentlicht =>
      !!v &&
      typeof v === "object" &&
      text(v.version) &&
      text(v.datum) &&
      text(v.commit) &&
      text(v.manifest) &&
      text(v.release) &&
      Array.isArray(v.notizen) &&
      v.notizen.every((n: unknown) => typeof n === "string" && n.length <= 500),
  );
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
