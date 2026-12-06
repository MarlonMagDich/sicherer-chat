// Disturbed chats and pending-commit handling against the local server (BA-13 T08: PB-01, PA-02).
import { afterAll, beforeAll, describe, expect, it } from "vitest";
import { ApiFehler } from "./api";
import { b64, zufall } from "./bytes";
import { ziel } from "./inhalt";
import { serverStarten, verbinden, type Client, type Testserver } from "./testserver";

let s: Testserver;

beforeAll(async () => {
  s = await serverStarten();
}, 30_000);

afterAll(() => s?.beenden());

const TAG = 24 * 3600_000;
const roh = (gruppe: string) => Uint8Array.from(Buffer.from(gruppe, "base64url"));

/** Deposits `daten` as a commit with the client's current token, as a malicious member could. */
async function fremderCommit(c: Client, gruppe: string, daten: Uint8Array): Promise<void> {
  const k = (await c.kontakte.zuGruppe(gruppe))!;
  const relais = await c.relais();
  await relais.anfrage("einwerfen", {
    ...ziel(k),
    epoche: c.kb.epoche(roh(gruppe)),
    commit: true,
    erwartet: c.kb.mitglieder(roh(gruppe)).length,
    neuer_token: b64(zufall(32)),
    daten: b64(daten),
  });
}

/** Relay wrapper: acks are lost (the next fetch delivers the same items again). */
function ohneQuittung(c: Client): () => void {
  const echt = Object.getPrototypeOf(c).relais.bind(c) as Client["relais"];
  c.relais = async () => {
    const r = await echt();
    return {
      anfrage: async (typ: string, f?: Record<string, unknown>) => {
        if (typ === "quittieren") throw new ApiFehler("netzwerk", 0);
        return r.anfrage(typ, f);
      },
    };
  };
  return () => {
    c.relais = echt;
  };
}

describe("PB-01: ungültiger Commit eines Mitglieds", () => {
  let zeit = Date.UTC(2026, 11, 6);
  const uhr = () => zeit;
  let anna: Client;
  let ben: Client;
  let gruppe = "";

  beforeAll(async () => {
    anna = await s.client("anna", uhr);
    ben = await s.client("ben", uhr);
    gruppe = await verbinden(anna, ben);
    await anna.nachrichten.senden(gruppe, "Start");
    await ben.nachrichten.abholen(gruppe);
  }, 30_000);

  it("erneut zugestellter gültiger Commit (verlorene Quittung) stört den Chat nicht", async () => {
    zeit += 7 * TAG;
    const zurueck = ohneQuittung(ben);
    expect(await anna.nachrichten.pflegen(gruppe)).toBe("bestaetigt");
    await ben.nachrichten.abholen(gruppe).catch(() => undefined);
    zurueck();
    expect(ben.kb.epoche(roh(gruppe))).toBe(anna.kb.epoche(roh(gruppe)));
    // The same commit comes again (cursor not moved) and fails in the kern: no disturbance.
    const echt = ben.relais.bind(ben);
    let commits = 0;
    ben.relais = async () => {
      const r = await echt();
      return {
        anfrage: async (typ: string, f?: Record<string, unknown>) => {
          const a = await r.anfrage(typ, f);
          if (typ === "abholen") commits += (a.eintraege as { commit?: boolean }[]).filter((e) => e.commit).length;
          return a;
        },
      };
    };
    await ben.nachrichten.abholen(gruppe);
    ben.relais = echt;
    expect(commits).toBe(1);
    expect((await ben.nachrichten.chat(gruppe)).gestoert).toBeUndefined();
    await ben.nachrichten.senden(gruppe, "nach dem Update");
    await anna.nachrichten.abholen(gruppe);
    expect((await anna.nachrichten.chat(gruppe)).nachrichten.at(-1)?.text).toBe("nach dem Update");
  });

  it("Müll-Commit mit eigenem Token: Chat gestört, nichts wird mehr gesendet", async () => {
    await fremderCommit(ben, gruppe, zufall(200));
    await anna.nachrichten.abholen(gruppe);
    const c = await anna.nachrichten.chat(gruppe);
    expect(c.gestoert).toBe(true);
    expect((await anna.nachrichten.uebersicht()).find((z) => z.gruppe === gruppe)?.gestoert).toBe(true);
    // Persisted with the chat record.
    anna.nachrichten.vergessen();
    expect((await anna.nachrichten.chat(gruppe)).gestoert).toBe(true);
    // Sending stops (like the key-change pause): the message stays queued, no deposit, no commit.
    let eingeworfen = 0;
    const echt = Object.getPrototypeOf(anna).relais.bind(anna) as Client["relais"];
    anna.relais = async () => {
      const r = await echt();
      return {
        anfrage: (typ: string, f?: Record<string, unknown>) => {
          if (typ === "einwerfen") eingeworfen++;
          return r.anfrage(typ, f);
        },
      };
    };
    await anna.nachrichten.senden(gruppe, "kommt nicht an");
    zeit += 7 * TAG;
    expect(await anna.nachrichten.pflegen(gruppe)).toBe("nicht_faellig");
    anna.relais = echt;
    expect(eingeworfen).toBe(0);
    expect((await anna.nachrichten.chat(gruppe)).nachrichten.at(-1)?.zustand).toBe("wird_gesendet");
  });

  it("gültige Anwendungsnachricht als Commit eingeworfen: ebenfalls gestört (PA-03)", async () => {
    const carla = await s.client("carla", uhr);
    const dirk = await s.client("dirk", uhr);
    const g = await verbinden(carla, dirk);
    const nachricht = dirk.kb.senden(roh(g), new TextEncoder().encode('{"v":1}'));
    await fremderCommit(dirk, g, nachricht);
    await carla.nachrichten.abholen(g);
    expect((await carla.nachrichten.chat(g)).gestoert).toBe(true);
  });
});

describe("PA-02: eigener offener Commit ohne Gegenstück im Kern", () => {
  let zeit = Date.UTC(2026, 11, 6);
  const uhr = () => zeit;

  /** Own Update commit accepted by the server, answer lost: stays pending in chat and kern. */
  async function offenerCommit(a: Client, gruppe: string): Promise<void> {
    await a.nachrichten.senden(gruppe, "Start"); // chat record (update counter) stored now
    zeit += 8 * TAG;
    const echt = Object.getPrototypeOf(a).relais.bind(a) as Client["relais"];
    a.relais = async () => {
      const r = await echt();
      return {
        anfrage: async (typ: string, f?: Record<string, unknown>) => {
          const x = await r.anfrage(typ, f);
          if (typ === "einwerfen" && f?.commit === true) throw new ApiFehler("netzwerk", 0);
          return x;
        },
      };
    };
    expect(await a.nachrichten.pflegen(gruppe)).toBe("offen");
    a.relais = echt;
  }

  it("Kern hat ihn verloren: kein Dauerfehler, Chat als gestört markiert", async () => {
    const gina = await s.client("gina", uhr);
    const hans = await s.client("hans", uhr);
    const g = await verbinden(gina, hans);
    await offenerCommit(gina, g);
    // E.g. a replayed commit cleared it before PA-02. Its own commit then shows up in the mailbox.
    gina.kb.verworfen(roh(g));
    await gina.nachrichten.abholen(g);
    const c = await gina.nachrichten.chat(g);
    expect([c.offenerCommit, c.gestoert]).toEqual([undefined, true]);
    await gina.nachrichten.abholen(g);
  });
});
