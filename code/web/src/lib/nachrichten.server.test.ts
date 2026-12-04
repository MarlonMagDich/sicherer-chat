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
