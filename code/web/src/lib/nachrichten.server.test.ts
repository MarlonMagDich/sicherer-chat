// Messaging between simulated clients against the local server (BA-07 T01–T08).
import { afterAll, beforeAll, describe, expect, it } from "vitest";
import { ApiFehler } from "./api";
import { serverStarten, verbinden, type Client, type Testserver } from "./testserver";

let s: Testserver;

beforeAll(async () => {
  s = await serverStarten();
}, 30_000);

afterAll(() => s?.beenden());

const texte = async (c: Client, gruppe: string) => (await c.nachrichten.chat(gruppe)).nachrichten.map((n) => n.text);

describe("Nachrichten über den Server", () => {
  let anna: Client;
  let ben: Client;
  let gruppe = "";

  beforeAll(async () => {
    anna = await s.client("anna");
    ben = await s.client("ben");
    gruppe = await verbinden(anna, ben);
  }, 30_000);

  it("Hin und zurück: verschlüsselt, ohne Absender eingeworfen, quittiert", async () => {
    const n = await anna.nachrichten.senden(gruppe, "Hallo Ben");
    expect((await anna.nachrichten.chat(gruppe)).nachrichten[0]?.zustand).toBe("gesendet");
    expect(n.text).toBe("Hallo Ben");
    await ben.nachrichten.abholen(gruppe);
    expect(await texte(ben, gruppe)).toEqual(["Hallo Ben"]);
    const empfangen = (await ben.nachrichten.chat(gruppe)).nachrichten[0];
    expect(empfangen?.eigen).toBe(false);

    await ben.nachrichten.senden(gruppe, "Hallo Anna\nzweite Zeile");
    await anna.nachrichten.abholen(gruppe);
    expect(await texte(anna, gruppe)).toEqual(["Hallo Ben", "Hallo Anna\nzweite Zeile"]);
    // Every device acked Anna's message: it is gone from the server → „zugestellt“.
    await anna.nachrichten.abholen(gruppe);
    expect((await anna.nachrichten.chat(gruppe)).nachrichten[0]?.zustand).toBe("zugestellt");
    // Fetching again brings nothing twice.
    await ben.nachrichten.abholen(gruppe);
    expect(await texte(ben, gruppe)).toEqual(["Hallo Ben", "Hallo Anna\nzweite Zeile"]);
  });

  it("Offline: Warteschlange „wird gesendet“, später gesendet; verlorene Quittung → keine Dublette", async () => {
    const echt = anna.relais.bind(anna);
    anna.relais = () => Promise.reject(new ApiFehler("netzwerk", 0));
    await anna.nachrichten.senden(gruppe, "offline geschrieben");
    const c = await anna.nachrichten.chat(gruppe);
    expect(c.nachrichten.at(-1)?.zustand).toBe("wird_gesendet");

    // Deposit reaches the server, the answer is lost.
    anna.relais = async () => {
      const r = await echt();
      return {
        anfrage: async (typ: string, f?: Record<string, unknown>) => {
          const a = await r.anfrage(typ, f);
          if (typ === "einwerfen") throw new ApiFehler("netzwerk", 0);
          return a;
        },
      };
    };
    await expect(anna.nachrichten.ausgang(gruppe)).rejects.toThrow();
    expect(c.nachrichten.at(-1)?.zustand).toBe("wird_gesendet");
    anna.relais = echt;
    await anna.nachrichten.ausgang(gruppe);
    expect(c.nachrichten.at(-1)?.zustand).toBe("gesendet");
    await ben.nachrichten.abholen(gruppe);
    expect((await texte(ben, gruppe)).filter((t) => t === "offline geschrieben")).toHaveLength(1);
    // Anna fetches her own first copy back (unknown seq, cannot decrypt own message): dropped.
    await anna.nachrichten.abholen(gruppe);
    expect((await texte(anna, gruppe)).filter((t) => t === "offline geschrieben")).toHaveLength(1);
  });
});

describe("Epochen: Update-Commits", () => {
  let zeit = Date.UTC(2026, 11, 4);
  const uhr = () => zeit;
  const TAG = 24 * 3600_000;
  let carla: Client;
  let dirk: Client;
  let gruppe = "";

  const epoche = (c: Client) => c.kb.epoche(Uint8Array.from(Buffer.from(gruppe, "base64url")));
  const token = async (c: Client) => (await c.kontakte.zuGruppe(gruppe))?.postfach.token;
  async function hinUndHer(text: string) {
    await carla.nachrichten.senden(gruppe, `${text} von Carla`);
    await dirk.nachrichten.abholen(gruppe);
    await dirk.nachrichten.senden(gruppe, `${text} von Dirk`);
    await carla.nachrichten.abholen(gruppe);
    expect((await texte(dirk, gruppe)).at(-2)).toBe(`${text} von Carla`);
    expect((await texte(carla, gruppe)).at(-1)).toBe(`${text} von Dirk`);
  }
  /** Relay wrapper that can hold or break commit deposits. */
  function haken(c: Client, vorCommit: () => Promise<void>, nachCommit?: () => void) {
    const echt = Object.getPrototypeOf(c).relais.bind(c) as Client["relais"];
    c.relais = async () => {
      const r = await echt();
      return {
        anfrage: async (typ: string, f?: Record<string, unknown>) => {
          const commit = typ === "einwerfen" && f?.commit === true;
          if (commit) await vorCommit();
          const a = await r.anfrage(typ, f);
          if (commit) nachCommit?.();
          return a;
        },
      };
    };
    return () => {
      c.relais = echt;
    };
  }

  beforeAll(async () => {
    carla = await s.client("carla", uhr);
    dirk = await s.client("dirk", uhr);
    gruppe = await verbinden(carla, dirk);
    await hinUndHer("Start");
  }, 30_000);

  it("nach 7 Tagen: Update erst nach Server-Bestätigung, Token rotiert, Chat geht weiter", async () => {
    const e0 = epoche(carla);
    expect(await carla.nachrichten.pflegen(gruppe)).toBe("nicht_faellig");
    zeit += 7 * TAG;
    expect(await carla.nachrichten.pflegen(gruppe)).toBe("bestaetigt");
    expect(epoche(carla)).toBe(e0 + 1);
    await dirk.nachrichten.abholen(gruppe);
    expect(epoche(dirk)).toBe(e0 + 1);
    expect(await token(dirk)).toBe(await token(carla));
    await hinUndHer("Nach Update");
  });

  it("nach 100 eigenen Nachrichten: Update beim Senden", async () => {
    await dirk.nachrichten.pflegen(gruppe); // Dirk is due too (7 days)
    await carla.nachrichten.abholen(gruppe);
    const e0 = epoche(carla);
    const c = await carla.nachrichten.chat(gruppe);
    c.update = { zeit, nachrichten: 99 };
    await carla.nachrichten.senden(gruppe, "Nummer 100");
    expect(epoche(carla)).toBe(e0 + 1);
    expect(c.update?.nachrichten).toBe(0);
    await hinUndHer("Nach 100");
  });

  it("Wettlauf: beide committen, einer gewinnt, der andere verwirft und holt nach", async () => {
    zeit += 7 * TAG;
    const e0 = epoche(carla);
    let angekommen!: () => void;
    const dirkBereit = new Promise<void>((r) => (angekommen = r));
    let freigeben!: () => void;
    const frei = new Promise<void>((r) => (freigeben = r));
    const zurueck = haken(dirk, async () => {
      angekommen();
      await frei;
    });
    const d = dirk.nachrichten.pflegen(gruppe);
    await dirkBereit; // Dirk's commit for e0 exists, not yet deposited.
    expect(await carla.nachrichten.pflegen(gruppe)).toBe("bestaetigt");
    freigeben();
    expect(await d).toBe("verloren");
    zurueck();
    expect([epoche(carla), epoche(dirk)]).toEqual([e0 + 1, e0 + 1]);
    // Dirk is still due: his next send carries the retried Update, which wins this time.
    await hinUndHer("Nach Wettlauf");
    expect([epoche(carla), epoche(dirk)]).toEqual([e0 + 2, e0 + 2]);
    expect(await dirk.nachrichten.pflegen(gruppe)).toBe("nicht_faellig");
    await hinUndHer("Nach zweitem Update");
  });

  it("verlorene Antwort auf den Commit: bleibt offen, eigener Commit im Postfach bestätigt ihn", async () => {
    zeit += 7 * TAG;
    await dirk.nachrichten.abholen(gruppe);
    const e0 = epoche(carla);
    const zurueck = haken(
      carla,
      () => Promise.resolve(),
      () => {
        throw new ApiFehler("netzwerk", 0);
      },
    );
    expect(await carla.nachrichten.pflegen(gruppe)).toBe("offen");
    zurueck();
    expect((await carla.nachrichten.chat(gruppe)).offenerCommit).toBeDefined();
    await carla.nachrichten.abholen(gruppe);
    expect((await carla.nachrichten.chat(gruppe)).offenerCommit).toBeUndefined();
    expect(epoche(carla)).toBe(e0 + 1);
    await dirk.nachrichten.abholen(gruppe);
    expect(epoche(dirk)).toBe(e0 + 1);
    await hinUndHer("Nach offenem Commit");
  });
});

describe("Reihenfolge, alte Epochen, fremde Blätter, Links", () => {
  let gerd: Client;
  let hilde: Client;
  let ida: Client;
  let gruppe = "";
  const g = () => Uint8Array.from(Buffer.from(gruppe, "base64url"));
  const inhalt = (text: string, zeit: number) =>
    new TextEncoder().encode(JSON.stringify({ v: 1, art: "text", id: Buffer.from(text.padEnd(16, ".")).subarray(0, 16).toString("base64url"), zeit, text }));
  async function einwerfen(von: Client, daten: Uint8Array, epoche: number, extra: Record<string, unknown> = {}) {
    const k = (await von.kontakte.zuGruppe(gruppe))!;
    const r = await von.relais();
    return r.anfrage("einwerfen", {
      ziel: "gruppe",
      postfach: k.postfach.id,
      token: k.postfach.token,
      epoche,
      commit: false,
      erwartet: von.kb.mitglieder(g()).length,
      daten: Buffer.from(daten).toString("base64url"),
      ...extra,
    });
  }

  beforeAll(async () => {
    gerd = await s.client("gerd");
    hilde = await s.client("hilde");
    ida = await s.client("ida");
    gruppe = await verbinden(gerd, hilde);
  }, 30_000);

  it("Zustellung außer der Reihe: beide Nachrichten kommen an, Anzeige nach Sendezeit", async () => {
    const e = gerd.kb.epoche(g());
    const m1 = gerd.kb.senden(g(), inhalt("eins", 1000));
    const m2 = gerd.kb.senden(g(), inhalt("zwei", 2000));
    await einwerfen(gerd, m2, e);
    await einwerfen(gerd, m1, e);
    await hilde.nachrichten.abholen(gruppe);
    expect(await texte(hilde, gruppe)).toEqual(["eins", "zwei"]);
  });

  it("Nachricht aus der vorigen Epoche nach einem Commit wird noch entschlüsselt", async () => {
    const e = gerd.kb.epoche(g());
    const alt = gerd.kb.senden(g(), inhalt("alt", 3000));
    const c = await hilde.nachrichten.chat(gruppe);
    c.update = { zeit: 0, nachrichten: 0 };
    expect(await hilde.nachrichten.pflegen(gruppe)).toBe("bestaetigt");
    expect(hilde.kb.epoche(g())).toBe(e + 1);
    await einwerfen(gerd, alt, e); // server accepts older epochs for application messages
    await hilde.nachrichten.abholen(gruppe);
    expect((await texte(hilde, gruppe)).at(-1)).toBe("alt");
    await gerd.nachrichten.abholen(gruppe);
    expect(gerd.kb.epoche(g())).toBe(e + 1);
  });

  it("Nachricht eines unbekannten Blatts wird verworfen, Chat pausiert", async () => {
    // Hilde's device adds a leaf of another account through the server (broken/malicious client).
    const k = (await hilde.kontakte.zuGruppe(gruppe))!;
    const a = hilde.kb.hinzufuegen(g(), [ida.kb.schluesselpakete(1)[0]!]);
    const r = await hilde.relais();
    await r.anfrage("einwerfen", {
      ziel: "gruppe",
      postfach: k.postfach.id,
      token: k.postfach.token,
      epoche: a.epoche,
      commit: true,
      erwartet: 2,
      neuer_token: Buffer.from(a.neuerToken).toString("base64url"),
      daten: Buffer.from(a.commit).toString("base64url"),
    });
    hilde.kb.bestaetigt(g());
    ida.kb.beitreten(a.welcome!);
    const p = ida.kb.postfach(g());
    const fremd = ida.kb.senden(g(), inhalt("fremd", 4000));
    const ri = await ida.relais();
    await ri.anfrage("einwerfen", {
      ziel: "gruppe",
      postfach: k.postfach.id,
      token: Buffer.from(p.token).toString("base64url"),
      epoche: p.epoche,
      commit: false,
      erwartet: 3,
      daten: Buffer.from(fremd).toString("base64url"),
    });
    await gerd.nachrichten.abholen(gruppe);
    expect(await texte(gerd, gruppe)).not.toContain("fremd");
    expect((await gerd.kontakte.zuGruppe(gruppe))?.zustand).toBe("schluessel_geaendert");
    // Paused: sending stays queued.
    await gerd.nachrichten.senden(gruppe, "wartet");
    expect((await gerd.nachrichten.chat(gruppe)).nachrichten.at(-1)?.zustand).toBe("wird_gesendet");
  });

  it("Links: kein Netzwerkzugriff auf das Linkziel beim Senden und Empfangen", async () => {
    // Hilde → Gerd (Gerd's side is paused, but Hilde's device is a known leaf).
    const [anna, ben, gr] = [hilde, gerd, gruppe];
    const echt = globalThis.fetch;
    const ziele: string[] = [];
    globalThis.fetch = ((u: RequestInfo | URL, i?: RequestInit) => {
      ziele.push(String(u instanceof Request ? u.url : u));
      return echt(u, i);
    }) as typeof fetch;
    try {
      await anna.nachrichten.senden(gr, "Siehe https://example.org/vorschau und www.example.com");
      await ben.nachrichten.abholen(gr);
    } finally {
      globalThis.fetch = echt;
    }
    expect((await texte(ben, gr)).at(-1)).toContain("https://example.org/vorschau");
    expect(ziele.filter((z) => z.includes("example."))).toEqual([]);
  });
});

describe("Selbstlöschen und Chat-Regel mit gestellter Uhr", () => {
  let zeit = Date.UTC(2026, 11, 10, 9);
  const uhr = () => zeit;
  const STD = 3600_000;
  let lea: Client;
  let mia: Client;
  let gruppe = "";

  beforeAll(async () => {
    lea = await s.client("lea", uhr);
    mia = await s.client("mia", uhr);
    gruppe = await verbinden(lea, mia);
  }, 30_000);

  it("gelesen: 1 Tag nach Ansehen; ungelesen: 4 Tage; eigene Kopie ab Senden – auf beiden Seiten", async () => {
    await lea.nachrichten.senden(gruppe, "gelesen");
    await lea.nachrichten.senden(gruppe, "ungelesen bleibt länger");
    await mia.nachrichten.abholen(gruppe);
    // Mia views only the first one (the chat view marks all; here directly in the record).
    const c = await mia.nachrichten.chat(gruppe);
    zeit += 2 * STD;
    c.nachrichten[0]!.angesehen = zeit;
    zeit += 23 * STD; // 25 h after sending: Lea's own copies are gone, Mia's viewed one not yet
    expect(await lea.nachrichten.fegen()).toBe(2);
    expect(await texte(lea, gruppe)).toEqual([]);
    expect(await mia.nachrichten.fegen()).toBe(0);
    zeit += 1 * STD;
    expect(await mia.nachrichten.fegen()).toBe(1);
    expect(await texte(mia, gruppe)).toEqual(["ungelesen bleibt länger"]);
    zeit += 70 * STD; // 96 h after arrival
    expect(await mia.nachrichten.fegen()).toBe(1);
    expect(await texte(mia, gruppe)).toEqual([]);
    // No trace in the stored record either.
    const roh = await mia.tresor.lesenJson<{ nachrichten: unknown[] }>(`chat:${gruppe}`);
    expect(JSON.stringify(roh)).not.toContain("ungelesen bleibt");
    expect((await mia.nachrichten.uebersicht())[0]?.letzte).toBeUndefined();
  });

  it("Chat-Regel: verschlüsselt synchronisiert, beide Seiten löschen gleich; letzter Schreiber gewinnt", async () => {
    const regel = { nachAnsehen: 1 * STD, ungesehen: 24 * STD };
    await lea.nachrichten.regelSetzen(gruppe, regel);
    await mia.nachrichten.abholen(gruppe);
    expect(mia.nachrichten.regel(await mia.nachrichten.chat(gruppe))).toEqual(regel);
    expect(lea.nachrichten.regel(await lea.nachrichten.chat(gruppe))).toEqual(regel);

    await mia.nachrichten.senden(gruppe, "kurzlebig");
    await lea.nachrichten.abholen(gruppe);
    await lea.nachrichten.ansehen(gruppe);
    zeit += 1 * STD;
    expect(await mia.nachrichten.fegen()).toBe(1);
    expect(await lea.nachrichten.fegen()).toBe(1);

    // Both change it at once: the later one wins everywhere.
    const frueh = { nachAnsehen: 6 * STD, ungesehen: 48 * STD };
    const spaet = { nachAnsehen: 72 * STD, ungesehen: 168 * STD };
    await lea.nachrichten.regelSetzen(gruppe, frueh);
    zeit += 1000;
    await mia.nachrichten.regelSetzen(gruppe, spaet);
    await lea.nachrichten.abholen(gruppe);
    await mia.nachrichten.abholen(gruppe);
    expect(lea.nachrichten.regel(await lea.nachrichten.chat(gruppe))).toEqual(spaet);
    expect(mia.nachrichten.regel(await mia.nachrichten.chat(gruppe))).toEqual(spaet);

    // Back to the defaults (each side's settings, D-02).
    await mia.nachrichten.regelSetzen(gruppe, null);
    await lea.nachrichten.abholen(gruppe);
    expect(lea.nachrichten.regel(await lea.nachrichten.chat(gruppe))).toEqual({ nachAnsehen: 24 * STD, ungesehen: 96 * STD });
  });
});
