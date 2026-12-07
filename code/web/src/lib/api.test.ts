import { describe, expect, it } from "vitest";
import { Api, ApiFehler, fehlertext, wartezeit } from "./api";
import { b64 } from "./bytes";

type Aufruf = { url: string; methode: string; body?: Record<string, unknown>; auth?: string };

/** Fake server: answers from a table of handlers keyed by "METHOD /path". */
function attrappe(antworten: Record<string, (a: Aufruf) => [number, unknown]>) {
  const aufrufe: Aufruf[] = [];
  const f = (async (url: string, init: RequestInit) => {
    const headers = (init.headers ?? {}) as Record<string, string>;
    const a: Aufruf = {
      url,
      methode: init.method ?? "GET",
      body: init.body ? (JSON.parse(String(init.body)) as Record<string, unknown>) : undefined,
      auth: headers.authorization,
    };
    aufrufe.push(a);
    const h = antworten[`${a.methode} ${url.replace(/^https?:\/\/[^/]+/, "")}`];
    if (!h) return new Response(JSON.stringify({ fehler: "nicht_gefunden" }), { status: 404 });
    const [status, body] = h(a);
    return new Response(body === undefined ? "" : JSON.stringify(body), { status });
  }) as typeof fetch;
  return { f, aufrufe };
}

const h32 = new Uint8Array(32).fill(7);
const sig = { ed25519: new Uint8Array(64).fill(1), mldsa: new Uint8Array(3309).fill(2) };

describe("Api", () => {
  it("challenge login with base URL, then authorised requests", async () => {
    const { f, aufrufe } = attrappe({
      "POST /api/herausforderung": () => [200, { herausforderung: b64(h32) }],
      "POST /api/anmeldung": () => [200, { sitzung: "tok", name: "alice" }],
      "GET /api/schluesselpakete": () => [200, { schluesselpakete: 3, reserve: true, wenige_schluesselpakete: true }],
    });
    const api = new Api({ basis: "https://chat.example/", fetch: f });
    let signiert: Uint8Array | undefined;
    api.geraetSetzen(new Uint8Array(32).fill(9), async (h) => {
      signiert = h;
      return sig;
    });
    const s = await api.schluesselStatus();
    expect(s.schluesselpakete).toBe(3);
    expect(signiert).toEqual(h32);
    expect(aufrufe.map((a) => a.url)).toEqual([
      "https://chat.example/api/herausforderung",
      "https://chat.example/api/anmeldung",
      "https://chat.example/api/schluesselpakete",
    ]);
    expect(aufrufe[1].body?.signatur_ed25519).toBe(b64(sig.ed25519));
    expect(aufrufe[2].auth).toBe("Bearer tok");
    expect(api.wsUrl()).toBe("wss://chat.example/api/ws");
  });

  it("re-login once on expired session", async () => {
    let n = 0;
    const { f } = attrappe({
      "POST /api/herausforderung": () => [200, { herausforderung: b64(h32) }],
      "POST /api/anmeldung": () => [200, { sitzung: `neu${++n}` }],
      "POST /api/einladungen": (a) =>
        a.auth === "Bearer neu1" ? [201, { code: "abcd", offen: 1, max: 5 }] : [401, { fehler: "nicht_angemeldet" }],
    });
    const api = new Api({ fetch: f });
    api.sitzung = "alt";
    api.geraetSetzen(new Uint8Array(32), async () => sig);
    expect((await api.einladungErstellen()).code).toBe("abcd");
  });

  it("German error texts from server codes", async () => {
    const { f } = attrappe({
      "POST /api/name": () => [403, { fehler: "einladung_ungueltig" }],
      "POST /api/herausforderung": () => [502, "<html>"],
    });
    const api = new Api({ fetch: f });
    const e = await api.nameFrei("bob", "x").catch((e: unknown) => e);
    expect(e).toBeInstanceOf(ApiFehler);
    expect((e as ApiFehler).message).toBe(fehlertext("einladung_ungueltig"));
    expect((e as ApiFehler).message).toMatch(/Einladungscode/);
    await expect(api.herausforderung()).rejects.toMatchObject({ code: "intern" });
    const offline = new Api({ fetch: (async () => { throw new TypeError("x"); }) as typeof fetch });
    await expect(offline.herausforderung()).rejects.toMatchObject({ code: "netzwerk" });
    expect(fehlertext("unbekannt")).toMatch(/^Unbekannter Fehler/);
    expect(fehlertext("speicher_voll")).toBe("Der Server hat gerade keinen Speicherplatz frei. Versuche es später erneut.");
  });

  it("without device keys a session request fails with nicht_angemeldet", async () => {
    const api = new Api({ fetch: attrappe({}).f });
    await expect(api.schluesselStatus()).rejects.toMatchObject({ code: "nicht_angemeldet" });
  });

  it("backoff grows to 60 s", () => {
    expect(wartezeit(0, 0.5)).toBe(1000);
    expect(wartezeit(3, 0.5)).toBe(8000);
    expect(wartezeit(20, 0.5)).toBe(60_000);
    expect(wartezeit(20, 1)).toBe(72_000);
  });
});
