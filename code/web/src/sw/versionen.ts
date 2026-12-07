// Version pinning and signed updates of the service worker (BA-10, R-14).
//
// The installed app runs only files of the pinned ("aktiv") version, served from the cache
// `sc-v<version>`. An update is staged only after the manifest signature (hybrid release key)
// and the SHA-256 of every file verified; it becomes active only on `aktivieren()`, which the
// page calls after the user confirmed („Jetzt aktualisieren“). Older versions are refused.
// Dependencies are injected so the logic is testable without a browser.

export const MANIFEST_URL = "/manifest.sig.json";
const ZUSTAND_CACHE = "sc-zustand";
const ZUSTAND_URL = "/__zustand";
const VERSION_PRAEFIX = "sc-v";

/** Same policy as the server (crates/server/src/statisch.rs), set on every cached response. */
export const CSP =
  "default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; connect-src 'self'; " +
  "img-src 'self' blob:; object-src 'none'; base-uri 'none'; frame-ancestors 'none'";

/** All security headers of the server (statisch.rs `KOPFZEILEN`), compared by tests/csp.sh (PC-07). */
export const KOPFZEILEN: Readonly<Record<string, string>> = {
  "content-security-policy": CSP,
  "strict-transport-security": "max-age=63072000; includeSubDomains",
  "referrer-policy": "no-referrer",
  "permissions-policy": "camera=(self), microphone=(), geolocation=(), payment=(), usb=(), interest-cohort=()",
  "x-content-type-options": "nosniff",
  "cross-origin-opener-policy": "same-origin",
};

export interface Manifest {
  format: 1;
  app: "sicherer-chat";
  version: string;
  notizen: string[];
  /** URL path → SHA-256 (hex). */
  dateien: Record<string, string>;
}

interface Zustand {
  /** Pinned version and its manifest text (as signed). */
  aktiv?: { version: string; manifest: string };
  /** Verified, fully staged update waiting for confirmation. */
  bereit?: { version: string; manifest: string };
}

export type Pruefung =
  | { stand: "aktuell"; version: string }
  | { stand: "bereit"; version: string; notizen: string[] }
  | { stand: "abgelehnt"; grund: "signatur" | "hash" | "rueckschritt" | "format"; version?: string }
  | { stand: "fehler"; meldung: string };

export interface Umgebung {
  /** Origin of the app (`self.location.origin`). */
  herkunft: string;
  caches: CacheStorage;
  fetch: typeof fetch;
  /** Hybrid signature check with the compiled-in release key. */
  signaturPruefen: (manifest: Uint8Array, signatur: Uint8Array) => Promise<boolean>;
}

/** Numeric dotted version compare (`1.10.0` > `1.9.3`); -1, 0, 1. */
export function versionVergleichen(a: string, b: string): number {
  const x = a.split(".").map(Number);
  const y = b.split(".").map(Number);
  for (let i = 0; i < Math.max(x.length, y.length); i++) {
    const d = (x[i] ?? 0) - (y[i] ?? 0);
    if (d) return d < 0 ? -1 : 1;
  }
  return 0;
}

function gueltig(m: unknown): m is Manifest {
  const v = m as Manifest;
  return (
    v?.format === 1 &&
    v.app === "sicherer-chat" &&
    typeof v.version === "string" &&
    /^\d+(\.\d+){0,3}$/.test(v.version) &&
    Array.isArray(v.notizen) &&
    v.notizen.every((n) => typeof n === "string") &&
    typeof v.dateien === "object" &&
    v.dateien !== null &&
    "/index.html" in v.dateien &&
    Object.entries(v.dateien).every(
      ([p, h]) => p.startsWith("/") && !p.startsWith("/api/") && /^[0-9a-f]{64}$/.test(h),
    )
  );
}

const TYPEN: Record<string, string> = {
  html: "text/html; charset=utf-8",
  js: "text/javascript; charset=utf-8",
  css: "text/css; charset=utf-8",
  wasm: "application/wasm",
  json: "application/json",
  webmanifest: "application/manifest+json",
  png: "image/png",
  svg: "image/svg+xml",
  ico: "image/x-icon",
  txt: "text/plain; charset=utf-8",
};

/** Response for a verified file: fixed type and security headers, never the server's. */
function antwortFuer(pfad: string, inhalt: ArrayBuffer): Response {
  const endung = pfad.slice(pfad.lastIndexOf(".") + 1);
  return new Response(inhalt, {
    headers: {
      "content-type": TYPEN[endung] ?? "application/octet-stream",
      ...KOPFZEILEN,
    },
  });
}

async function sha256(daten: ArrayBuffer): Promise<string> {
  const h = new Uint8Array(await crypto.subtle.digest("SHA-256", daten));
  return Array.from(h, (b) => b.toString(16).padStart(2, "0")).join("");
}

function base64(text: string): Uint8Array {
  const roh = atob(text);
  return Uint8Array.from(roh, (z) => z.charCodeAt(0));
}

export class Versionen {
  constructor(private u: Umgebung) {}

  async zustand(): Promise<Zustand> {
    const c = await this.u.caches.open(ZUSTAND_CACHE);
    const r = await c.match(ZUSTAND_URL);
    return r ? ((await r.json()) as Zustand) : {};
  }

  private async speichern(z: Zustand): Promise<void> {
    const c = await this.u.caches.open(ZUSTAND_CACHE);
    await c.put(ZUSTAND_URL, new Response(JSON.stringify(z)));
  }

  /** Pinned manifest, if any. */
  async aktiv(): Promise<Manifest | undefined> {
    const z = await this.zustand();
    return z.aktiv ? (JSON.parse(z.aktiv.manifest) as Manifest) : undefined;
  }

  /**
   * Fetches the server's manifest and, if it is a correctly signed newer version, stages all
   * its files (each hash checked). Never activates anything – except while no version is pinned
   * yet (trust on first use): from `install` and, if that check failed, from any later check
   * the page asks for (PC-06). The first pin answers „aktuell“, not an update offer.
   */
  async pruefen(): Promise<Pruefung> {
    let text: string;
    let signatur: Uint8Array;
    try {
      const r = await this.u.fetch(MANIFEST_URL, { cache: "no-store" });
      if (!r.ok) return { stand: "fehler", meldung: `manifest ${r.status}` };
      const roh = (await r.json()) as { manifest?: unknown; signatur?: unknown };
      if (typeof roh.manifest !== "string" || typeof roh.signatur !== "string") {
        return { stand: "abgelehnt", grund: "format" };
      }
      text = roh.manifest;
      signatur = base64(roh.signatur);
    } catch (e) {
      return { stand: "fehler", meldung: String(e) };
    }
    if (!(await this.u.signaturPruefen(new TextEncoder().encode(text), signatur))) {
      return { stand: "abgelehnt", grund: "signatur" };
    }
    let m: unknown;
    try {
      m = JSON.parse(text);
    } catch {
      return { stand: "abgelehnt", grund: "format" };
    }
    if (!gueltig(m)) return { stand: "abgelehnt", grund: "format" };

    const z = await this.zustand();
    if (z.aktiv) {
      const v = versionVergleichen(m.version, z.aktiv.version);
      if (v < 0) return { stand: "abgelehnt", grund: "rueckschritt", version: m.version };
      // Same version: the pinned files stay; a re-signed different manifest under the same
      // version number is not an update.
      if (v === 0) return { stand: "aktuell", version: z.aktiv.version };
    }
    if (z.bereit && versionVergleichen(m.version, z.bereit.version) < 0) {
      return { stand: "abgelehnt", grund: "rueckschritt", version: m.version };
    }
    if (z.bereit?.manifest === text) {
      return { stand: "bereit", version: m.version, notizen: m.notizen };
    }

    const name = VERSION_PRAEFIX + m.version;
    const alt = z.aktiv ? await this.u.caches.open(VERSION_PRAEFIX + z.aktiv.version) : undefined;
    const altManifest = z.aktiv ? (JSON.parse(z.aktiv.manifest) as Manifest) : undefined;
    await this.u.caches.delete(name);
    const neu = await this.u.caches.open(name);
    try {
      for (const [pfad, soll] of Object.entries(m.dateien)) {
        let inhalt: ArrayBuffer | undefined;
        if (alt && altManifest?.dateien[pfad] === soll) {
          inhalt = await (await alt.match(pfad))?.arrayBuffer();
        }
        if (!inhalt || (await sha256(inhalt)) !== soll) {
          const r = await this.u.fetch(pfad, { cache: "no-store" });
          if (!r.ok) throw new Error(`${pfad}: ${r.status}`);
          inhalt = await r.arrayBuffer();
        }
        if ((await sha256(inhalt)) !== soll) {
          await this.u.caches.delete(name);
          return { stand: "abgelehnt", grund: "hash", version: m.version };
        }
        await neu.put(pfad, antwortFuer(pfad, inhalt));
      }
    } catch (e) {
      await this.u.caches.delete(name);
      return { stand: "fehler", meldung: String(e) };
    }
    if (z.bereit && z.bereit.version !== m.version) {
      await this.u.caches.delete(VERSION_PRAEFIX + z.bereit.version);
    }
    await this.speichern({ ...z, bereit: { version: m.version, manifest: text } });
    if (!z.aktiv) {
      await this.aktivieren();
      return { stand: "aktuell", version: m.version };
    }
    return { stand: "bereit", version: m.version, notizen: m.notizen };
  }

  /** Makes the staged version the pinned one (after the user confirmed); drops old caches. */
  async aktivieren(): Promise<boolean> {
    const z = await this.zustand();
    if (!z.bereit) return false;
    if (z.aktiv && versionVergleichen(z.bereit.version, z.aktiv.version) <= 0) return false;
    await this.speichern({ aktiv: z.bereit });
    for (const n of await this.u.caches.keys()) {
      if (n.startsWith(VERSION_PRAEFIX) && n !== VERSION_PRAEFIX + z.bereit.version) {
        await this.u.caches.delete(n);
      }
    }
    return true;
  }

  /**
   * Response for a request from the pinned version, or `undefined` (→ network) for API calls,
   * files outside the manifest and while nothing is pinned. Pinned files never come from the
   * network: a file missing from the cache is a 503, not a fallback.
   */
  async antwort(anfrage: Request): Promise<Response | undefined> {
    if (anfrage.method !== "GET") return undefined;
    const url = new URL(anfrage.url);
    if (url.origin !== this.u.herkunft || url.pathname.startsWith("/api/")) return undefined;
    const z = await this.zustand();
    if (!z.aktiv) return undefined;
    const m = JSON.parse(z.aktiv.manifest) as Manifest;
    let pfad = url.pathname;
    if (!(pfad in m.dateien)) {
      if (anfrage.mode !== "navigate") return undefined;
      pfad = "/index.html";
    }
    const c = await this.u.caches.open(VERSION_PRAEFIX + z.aktiv.version);
    return (await c.match(pfad)) ?? new Response("", { status: 503 });
  }
}
