import { readFileSync } from "node:fs";
import { IDBFactory } from "fake-indexeddb";
import { beforeAll, beforeEach, describe, expect, it } from "vitest";
import { initSync } from "../kern/pkg/kern.js";
import { befehle, type Befehl, type Befehle } from "../kern/befehle";
import { webPlattform, type Plattform } from "../plattform";
import { Api } from "./api";
import { b64 } from "./bytes";
import { Konto, type KernZugriff } from "./konto";
import { NACHFUELLEN_UNTER, ZIEL, auffuellen } from "./schluessel";
import { Tresor } from "./speicher";

const KLEIN = { speicherKib: 19 * 1024, durchlaeufe: 2 };

/** Fake server holding the uploaded key packages of one device. */
class Server {
  pakete = 0;
  reserve = false;
  uploads: { pakete: number; reserve: boolean }[] = [];
  registriert: Record<string, unknown> | undefined;
  geloescht = false;

  fetch = (async (url: string, init: RequestInit) => {
    const body = init.body ? (JSON.parse(String(init.body)) as Record<string, unknown>) : {};
    const ok = (v: unknown, status = 200) => new Response(JSON.stringify(v), { status });
    switch (`${init.method} ${url}`) {
      case "POST /api/herausforderung":
        return ok({ herausforderung: b64(new Uint8Array(32).fill(3)) });
      case "POST /api/konto":
        this.registriert = body;
        return ok({ sitzung: "s1", name: body.name }, 201);
      case "POST /api/anmeldung":
        return ok({ sitzung: "s2" });
      case "GET /api/schluesselpakete":
        return ok(this.status());
      case "POST /api/schluesselpakete": {
        const p = (body.pakete as string[]).length;
        this.pakete += p;
        this.reserve ||= typeof body.reserve === "string";
        this.uploads.push({ pakete: p, reserve: typeof body.reserve === "string" });
        return ok(this.status());
      }
      case "DELETE /api/konto":
        this.geloescht = true;
        return new Response(null, { status: 204 });
    }
    return ok({ fehler: "nicht_gefunden" }, 404);
  }) as typeof fetch;

  status() {
    return { schluesselpakete: this.pakete, reserve: this.reserve, wenige_schluesselpakete: this.pakete < 10 };
  }
}

function kernDirekt(): KernZugriff & { beendet: number } {
  const z = {
    beendet: 0,
    rufen: (<B extends Befehl>(b: B, ...args: Parameters<Befehle[B]>) =>
      Promise.resolve((befehle[b] as (...a: unknown[]) => unknown)(...args))) as KernZugriff["rufen"],
    beenden: () => {
      z.beendet++;
      befehle.schliessen();
    },
  };
  return z;
}

let p: Plattform;
let server: Server;
let k: ReturnType<typeof kernDirekt>;
const neuesKonto = () => new Konto(p, new Tresor(p, (a, s, m, t) => Promise.resolve(befehle.argon2id(a, s, m, t)), KLEIN), new Api({ fetch: server.fetch }), k);

beforeAll(() => {
  initSync({ module: readFileSync(new URL("../kern/pkg/kern_bg.wasm", import.meta.url)) });
});

beforeEach(() => {
  p = webPlattform(new IDBFactory());
  server = new Server();
  k = kernDirekt();
});

describe("Konto", () => {
  it("registration uploads 100 key packages + last resort and stores everything encrypted", async () => {
    const konto = neuesKonto();
    await konto.registrieren("alice", " abcd-efgh ", "eine lange Passphrase");
    expect(server.registriert?.name).toBe("alice");
    expect(server.registriert?.einladung).toBe("abcd-efgh");
    const g = server.registriert?.geraet as Record<string, string>;
    expect(g.postfach).not.toBe(konto.daten?.postfachToken);
    expect(server.uploads).toEqual([{ pakete: ZIEL, reserve: true }]);
    // Records „kern“ and „konto“ under hashed names, plus the name key (PC-13).
    const namen = await p.speicher.schluessel("daten");
    expect(namen).toHaveLength(3);
    expect(namen).toContain("namen");
    expect(namen.filter((n) => n.startsWith("n1:"))).toHaveLength(2);
    expect(konto.offen).toBe(true);
  });

  it("lock wipes state; unlock restores the same identity", async () => {
    const konto = neuesKonto();
    await konto.registrieren("bob", "x", "eine lange Passphrase");
    const id = befehle.identitaet();
    const vorher = k.beendet;
    konto.sperren();
    expect(k.beendet).toBe(vorher + 1);
    expect(() => befehle.identitaet()).toThrow("keine Sitzung");
    expect(konto.offen).toBe(false);
    expect(konto.daten).toBeUndefined();
    expect(konto.api.sitzung).toBeUndefined();
    expect(konto.tresor.offen).toBe(false);
    await expect(konto.einstellungenSetzen({ sperrMinuten: 5 })).rejects.toThrow();

    const zweites = neuesKonto();
    expect(await zweites.entsperren("falsch und lang genug")).toBe(false);
    expect(await zweites.entsperren("eine lange Passphrase")).toBe(true);
    expect(befehle.identitaet()).toEqual(id);
    expect(zweites.daten?.name).toBe("bob");
    expect(zweites.daten?.einstellungen.sperrMinuten).toBe(15);
  });

  it("refill only below 20 or without last resort", async () => {
    const konto = neuesKonto();
    await konto.registrieren("carla", "x", "eine lange Passphrase");
    server.pakete = NACHFUELLEN_UNTER;
    expect(await konto.schluesselAuffuellen()).toBe(0);
    server.pakete = NACHFUELLEN_UNTER - 1;
    expect(await konto.schluesselAuffuellen()).toBe(ZIEL - NACHFUELLEN_UNTER + 1);
    server.pakete = 50;
    server.reserve = false;
    expect(await auffuellen(konto.api, k, () => konto.speichern())).toBe(0);
    expect(server.uploads.at(-1)).toEqual({ pakete: 0, reserve: true });
  });

  it("passphrase change and account deletion", async () => {
    const konto = neuesKonto();
    await konto.registrieren("dora", "x", "erste Passphrase lang");
    expect(await konto.passphraseAendern("erste Passphrase lang", "zweite Passphrase lang")).toBe(true);
    konto.sperren();
    expect(await konto.entsperren("zweite Passphrase lang")).toBe(true);
    await konto.loeschen();
    expect(server.geloescht).toBe(true);
    expect(await konto.eingerichtet()).toBe(false);
    expect(await p.speicher.schluessel("daten")).toEqual([]);
    expect(konto.offen).toBe(false);
  });

  it("server refusal stores nothing locally", async () => {
    const konto = new Konto(p, new Tresor(p), new Api({ fetch: (async () => new Response(JSON.stringify({ fehler: "einladung_ungueltig" }), { status: 403 })) as typeof fetch }), k);
    await expect(konto.registrieren("emil", "falsch", "eine lange Passphrase")).rejects.toMatchObject({ code: "einladung_ungueltig" });
    expect(await konto.eingerichtet()).toBe(false);
    expect(await p.speicher.schluessel("daten")).toEqual([]);
  });
});
