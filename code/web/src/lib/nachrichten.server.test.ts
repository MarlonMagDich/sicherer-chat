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
