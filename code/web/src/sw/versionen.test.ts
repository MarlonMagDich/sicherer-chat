// Signed updates of the service worker (BA-10 T08): real hybrid signatures (kern wasm), mocked
// Cache Storage and server.
import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { beforeAll, beforeEach, describe, expect, it } from "vitest";
import { initSync, releaseNeu, releaseOeffentlich, releasePruefen, releaseSignieren } from "../kern/pkg/kern.js";
import { KOPFZEILEN, Versionen, versionVergleichen, type Umgebung } from "./versionen";

const HERKUNFT = "https://chat.example";

/** In-memory Cache Storage: stores bytes + headers, hands out a fresh Response per match. */
class Speicher {
  caches = new Map<string, Map<string, { daten: ArrayBuffer; kopf: [string, string][] }>>();
  storage(): CacheStorage {
    const s = this;
    const pfad = (r: RequestInfo | URL) => new URL(typeof r === "string" ? r : r instanceof URL ? r.href : r.url, HERKUNFT).pathname;
    const offen = (name: string) => {
      let c = s.caches.get(name);
      if (!c) s.caches.set(name, (c = new Map()));
      const cache = c;
      return {
        async match(r: RequestInfo | URL) {
          const e = cache.get(pfad(r));
          return e ? new Response(e.daten.slice(0), { headers: e.kopf }) : undefined;
        },
        async put(r: RequestInfo | URL, a: Response) {
          cache.set(pfad(r), { daten: await a.arrayBuffer(), kopf: [...a.headers] });
        },
      } as unknown as Cache;
    };
    return {
      open: async (n: string) => offen(n),
      delete: async (n: string) => s.caches.delete(n),
      keys: async () => [...s.caches.keys()],
      match: async () => undefined,
      has: async (n: string) => s.caches.has(n),
    } as unknown as CacheStorage;
  }
}

const text = (s: string) => new TextEncoder().encode(s);
const hex = (d: Uint8Array) => createHash("sha256").update(d).digest("hex");

/** A served build: files plus a manifest signed with `geheim`. */
function build(geheim: Uint8Array, version: string, dateien: Record<string, string>) {
  const manifest = JSON.stringify({
    format: 1,
    app: "sicherer-chat",
    version,
    notizen: [`Neu in ${version}`],
    dateien: Object.fromEntries(Object.entries(dateien).map(([p, d]) => [p, hex(text(d))])),
  });
  const signatur = Buffer.from(releaseSignieren(geheim, text(manifest))).toString("base64");
  return { dateien: { ...dateien }, sig: JSON.stringify({ manifest, signatur }) };
}

let geheim: Uint8Array;
let oeffentlich: Uint8Array;
let server: { dateien: Record<string, string>; sig: string };
let abrufe: string[];
let speicher: Speicher;
let v: Versionen;

const V1 = { "/index.html": "<p>eins</p>", "/assets/app.1.js": "eins()", "/sw.js": "sw1" };
const V2 = { "/index.html": "<p>zwei</p>", "/assets/app.2.js": "zwei()", "/sw.js": "sw1" };

function umgebung(): Umgebung {
  return {
    herkunft: HERKUNFT,
    caches: speicher.storage(),
    fetch: (async (e: RequestInfo | URL) => {
      const p = String(e);
      abrufe.push(p);
      if (p === "/manifest.sig.json") return new Response(server.sig);
      const d = server.dateien[p];
      return d === undefined ? new Response("", { status: 404 }) : new Response(d);
    }) as typeof fetch,
    signaturPruefen: async (m, s) => releasePruefen(oeffentlich, m, s),
  };
}

const anfrage = (pfad: string, mode: RequestMode = "same-origin", method = "GET") =>
  ({ url: HERKUNFT + pfad, mode, method }) as Request;
const inhalt = async (pfad: string, mode?: RequestMode) => (await v.antwort(anfrage(pfad, mode)))?.text();

beforeAll(() => {
  initSync({ module: readFileSync(new URL("../kern/pkg/kern_bg.wasm", import.meta.url)) });
  geheim = releaseNeu();
  oeffentlich = releaseOeffentlich(geheim);
});

beforeEach(async () => {
  speicher = new Speicher();
  abrufe = [];
  server = build(geheim, "1.0.0", V1);
  v = new Versionen(umgebung());
  expect(await v.pruefen()).toEqual({ stand: "aktuell", version: "1.0.0" });
  expect((await v.aktiv())?.version).toBe("1.0.0");
});

describe("Signierte Versionen im Service Worker", () => {
  it("liefert nur die gepinnte Version, auch wenn der Server Dateien ohne neue Signatur ändert", async () => {
    server.dateien["/index.html"] = "<p>manipuliert</p>";
    server.dateien["/assets/app.1.js"] = "boese()";
    expect(await inhalt("/index.html")).toBe("<p>eins</p>");
    expect(await inhalt("/assets/app.1.js")).toBe("eins()");
    expect(await inhalt("/chat/123", "navigate")).toBe("<p>eins</p>");
    expect(await v.pruefen()).toEqual({ stand: "aktuell", version: "1.0.0" });
    const r = await v.antwort(anfrage("/index.html"));
    expect(r?.headers.get("content-security-policy")).toContain("default-src 'self'");
    // PC-07: every server security header (values compared with the server in tests/csp.sh).
    for (const k of ["strict-transport-security", "permissions-policy", "cross-origin-opener-policy", "x-content-type-options", "referrer-policy"]) {
      expect(r?.headers.get(k), k).toBe(KOPFZEILEN[k]);
    }
    // API, foreign files, other origins and non-GET go to the network.
    expect(await v.antwort(anfrage("/api/konto"))).toBeUndefined();
    expect(await v.antwort(anfrage("/versionen.json"))).toBeUndefined();
    expect(await v.antwort(anfrage("/index.html", "same-origin", "POST"))).toBeUndefined();
    expect(await v.antwort({ url: "https://andere.example/index.html", method: "GET", mode: "cors" } as Request)).toBeUndefined();
  });

  it("stellt ein gutes Update bereit, aktiviert es aber erst nach Bestätigung", async () => {
    server = build(geheim, "1.1.0", V2);
    expect(await v.pruefen()).toEqual({ stand: "bereit", version: "1.1.0", notizen: ["Neu in 1.1.0"] });
    expect(await inhalt("/index.html")).toBe("<p>eins</p>");
    expect((await v.aktiv())?.version).toBe("1.0.0");
    // Unchanged files are reused from the pinned cache, not fetched again.
    expect(abrufe.filter((a) => a === "/sw.js")).toHaveLength(1);
    expect(await v.aktivieren()).toBe(true);
    expect((await v.aktiv())?.version).toBe("1.1.0");
    expect(await inhalt("/index.html")).toBe("<p>zwei</p>");
    expect([...speicher.caches.keys()].filter((n) => n.startsWith("sc-v"))).toEqual(["sc-v1.1.0"]);
    expect(await v.aktivieren()).toBe(false);
  });

  it("lehnt eine falsche Signatur ab und stellt nichts bereit", async () => {
    const neu = build(geheim, "1.1.0", V2);
    const roh = JSON.parse(neu.sig) as { manifest: string; signatur: string };
    // Manifest changed after signing (a file hash swapped for the attacker's file).
    const boese = roh.manifest.replace(hex(text("zwei()")), hex(text("boese()")));
    server = { dateien: { ...V2, "/assets/app.2.js": "boese()" }, sig: JSON.stringify({ ...roh, manifest: boese }) };
    expect(await v.pruefen()).toEqual({ stand: "abgelehnt", grund: "signatur" });
    // Signature bytes flipped.
    const sig = Buffer.from(roh.signatur, "base64");
    sig[10] ^= 1;
    server = { dateien: V2, sig: JSON.stringify({ ...roh, signatur: sig.toString("base64") }) };
    expect(await v.pruefen()).toEqual({ stand: "abgelehnt", grund: "signatur" });
    // Correctly signed, but by another key.
    server = build(releaseNeu(), "1.1.0", V2);
    expect(await v.pruefen()).toEqual({ stand: "abgelehnt", grund: "signatur" });
    // Garbage.
    server = { dateien: V2, sig: JSON.stringify({ manifest: 1 }) };
    expect(await v.pruefen()).toEqual({ stand: "abgelehnt", grund: "format" });
    expect(await v.aktivieren()).toBe(false);
    expect((await v.zustand()).bereit).toBeUndefined();
    expect([...speicher.caches.keys()]).not.toContain("sc-v1.1.0");
    expect(await inhalt("/index.html")).toBe("<p>eins</p>");
  });

  it("lehnt Dateien ab, deren Hash nicht zum signierten Manifest passt", async () => {
    server = build(geheim, "1.1.0", V2);
    server.dateien["/assets/app.2.js"] = "boese()";
    expect(await v.pruefen()).toEqual({ stand: "abgelehnt", grund: "hash", version: "1.1.0" });
    expect([...speicher.caches.keys()]).not.toContain("sc-v1.1.0");
    expect(await v.aktivieren()).toBe(false);
    expect(await inhalt("/index.html")).toBe("<p>eins</p>");
  });

  it("lehnt die Rückkehr zu einer älteren, korrekt signierten Version ab", async () => {
    server = build(geheim, "1.1.0", V2);
    await v.pruefen();
    await v.aktivieren();
    server = build(geheim, "1.0.0", V1);
    expect(await v.pruefen()).toEqual({ stand: "abgelehnt", grund: "rueckschritt", version: "1.0.0" });
    server = build(geheim, "0.9.9", V1);
    expect(await v.pruefen()).toMatchObject({ stand: "abgelehnt", grund: "rueckschritt" });
    expect(await v.aktivieren()).toBe(false);
    expect(await inhalt("/index.html")).toBe("<p>zwei</p>");
  });

  it("lehnt auch eine ältere Version als das bereitgestellte Update ab", async () => {
    server = build(geheim, "1.2.0", V2);
    await v.pruefen();
    server = build(geheim, "1.1.0", V1);
    expect(await v.pruefen()).toMatchObject({ stand: "abgelehnt", grund: "rueckschritt" });
    expect((await v.zustand()).bereit?.version).toBe("1.2.0");
  });

  it("pinnt bei der Erstinstallation nichts Ungeprüftes", async () => {
    speicher = new Speicher();
    v = new Versionen(umgebung());
    server = build(releaseNeu(), "1.0.0", V1);
    expect(await v.pruefen()).toEqual({ stand: "abgelehnt", grund: "signatur" });
    expect(await v.aktiv()).toBeUndefined();
    expect(await v.antwort(anfrage("/index.html"))).toBeUndefined();
  });

  it("PC-06: scheitert die erste Prüfung, pinnt eine spätere Prüfung der Seite nach", async () => {
    speicher = new Speicher();
    v = new Versionen(umgebung());
    const gut = server;
    server = { ...gut, sig: "kaputt" };
    expect((await v.pruefen()).stand).toBe("fehler");
    expect(await v.aktiv()).toBeUndefined();
    server = gut;
    expect(await v.pruefen()).toEqual({ stand: "aktuell", version: "1.0.0" });
    expect((await v.aktiv())?.version).toBe("1.0.0");
    expect(await inhalt("/index.html")).toBe("<p>eins</p>");
  });

  it("vergleicht Versionen numerisch", () => {
    expect(versionVergleichen("1.10.0", "1.9.3")).toBe(1);
    expect(versionVergleichen("1.0", "1.0.0")).toBe(0);
    expect(versionVergleichen("0.9.9", "1.0.0")).toBe(-1);
  });
});
