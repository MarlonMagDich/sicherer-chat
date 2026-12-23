// Read receipts and typing between simulated clients against the local server (AE-23).
import { afterAll, beforeAll, describe, expect, it, vi } from "vitest";
import { ausB64 } from "./bytes";
import { serverStarten, verbinden, type Client, type Testserver } from "./testserver";

let s: Testserver;
let anna: Client;
let ben: Client;
let g = "";

const bis = (f: () => Promise<void> | void) => vi.waitFor(f, { timeout: 8000, interval: 50 });
const gelesen = async (c: Client, gruppe = g) => {
  const ids = await c.nachrichten.gelesene(gruppe);
  return (await c.nachrichten.chat(gruppe)).nachrichten.filter((n) => ids.has(n.id)).map((n) => n.text);
};
const texte = async (c: Client, gruppe = g) => (await c.nachrichten.chat(gruppe)).nachrichten.map((n) => n.text);
const leer = (c: Client, gruppe = g) =>
  bis(async () => expect((await c.nachrichten.chat(gruppe)).steuerAusgang ?? []).toEqual([]));

beforeAll(async () => {
  s = await serverStarten();
  anna = await s.client("anna");
  ben = await s.client("ben");
  g = await verbinden(anna, ben);
  for (const c of [anna, ben]) await c.chatsAbholen();
  // Both settings announced by themselves.
  await bis(async () => {
    expect((await anna.nachrichten.chat(g)).quittungenBekannt).toHaveLength(1);
    expect((await ben.nachrichten.chat(g)).quittungenBekannt).toHaveLength(1);
  });
}, 60_000);

afterAll(() => s?.beenden());

describe("Lesebestätigungen und Tippen über den Server", () => {
  it("gelesen erst nach dem Ansehen", async () => {
    await anna.nachrichten.senden(g, "eins");
    await bis(async () => expect(await texte(ben)).toEqual(["eins"]));
    expect(await gelesen(anna)).toEqual([]);
    await ben.nachrichten.ansehen(g);
    await bis(async () => expect(await gelesen(anna)).toEqual(["eins"]));
  }, 20_000);

  it("tippt: erscheint beim anderen, endet mit der Nachricht, wird nie eingeworfen", async () => {
    await leer(ben);
    const seqs = (await ben.nachrichten.chat(g)).eigeneSeqs.length;
    ben.nachrichten.tippen(g, true);
    await bis(() => expect(anna.nachrichten.tippende(g).map((t) => t.name)).toEqual(["ben"]));
    expect((await ben.nachrichten.chat(g)).eigeneSeqs).toHaveLength(seqs);
    expect((await ben.nachrichten.chat(g)).tipptSeitEinwurf).toBe(1);
    await ben.nachrichten.senden(g, "fertig");
    await bis(async () => expect(await texte(anna)).toContain("fertig"));
    expect(anna.nachrichten.tippende(g)).toEqual([]);
    expect((await ben.nachrichten.chat(g)).tipptSeitEinwurf).toBe(0);
    ben.nachrichten.tippen(g, false);
  }, 20_000);

  it("über den flüchtigen Weg kommt nichts anderes an, `tippt` nicht über das Postfach", async () => {
    const vorher = await texte(anna);
    const text = { v: 1, art: "text", id: "AAAAAAAAAAAAAAAAAAAAAA", zeit: 1, text: "eingeschmuggelt" };
    const daten = await ben.k.rufen("senden", ausB64(g), new TextEncoder().encode(JSON.stringify(text)));
    await anna.nachrichten.signalEmpfangen(g, daten);
    await anna.nachrichten.signalEmpfangen(g, new Uint8Array([1, 2, 3]));
    expect(await texte(anna)).toEqual(vorher);
    expect((await anna.nachrichten.chat(g)).gestoert).toBeUndefined();
  });

  it("eine Seite aus: keine Bestätigung, kein Tippen, beidseitig; wieder an meldet nach", async () => {
    await ben.nachrichten.quittungenSetzen(false, g);
    await bis(async () => expect((await anna.nachrichten.quittungen(g)).partnerAus).toBe(true));
    expect(await gelesen(anna)).toEqual([]);
    await anna.nachrichten.senden(g, "zwei");
    await bis(async () => expect(await texte(ben)).toContain("zwei"));
    await ben.nachrichten.ansehen(g);
    await anna.nachrichten.ansehen(g);
    anna.nachrichten.tippen(g, true);
    await new Promise((r) => setTimeout(r, 500));
    expect(ben.nachrichten.tippende(g)).toEqual([]);
    expect((await anna.nachrichten.chat(g)).tipptSeitEinwurf ?? 0).toBe(0);
    expect(await gelesen(anna)).toEqual([]);
    expect(await gelesen(ben)).toEqual([]);
    anna.nachrichten.tippen(g, false);

    await ben.nachrichten.quittungenSetzen(null, g);
    await bis(async () => expect(await gelesen(anna)).toEqual(["eins", "zwei"]));
    await bis(async () => expect(await gelesen(ben)).toEqual(["fertig"]));
    await leer(anna);
  }, 30_000);

  it("allgemeiner Schalter gilt für alle Chats und bleibt nach dem Entsperren", async () => {
    await anna.nachrichten.quittungenSetzen(false);
    expect(await anna.nachrichten.quittungen(g)).toMatchObject({ an: false, global: false });
    await bis(async () => expect((await ben.nachrichten.quittungen(g)).partnerAus).toBe(true));
    anna.sperren();
    expect(await anna.entsperren("eine lange Passphrase")).toBe(true);
    expect(anna.nachrichten.quittungenGlobal).toBe(false);
    anna.verbindungStarten();
    await anna.nachrichten.quittungenSetzen(true);
    await bis(async () => expect((await ben.nachrichten.quittungen(g)).partnerAus).toBe(false));
  }, 30_000);

  it("Gruppe: wer aus hat, sieht nichts; die anderen sehen sich weiter", async () => {
    const cara = await s.client("cara");
    await verbinden(anna, cara);
    const id = (await anna.nachrichten.gruppeAnlegen("Trio", await anna.kontakte.alle())).gruppe;
    for (const c of [ben, cara]) await bis(async () => expect(await c.gruppen.zuGruppe(id)).toBeDefined());
    await bis(async () => expect((await anna.nachrichten.chat(id)).quittungenBekannt).toHaveLength(2));
    await cara.nachrichten.quittungenSetzen(false, id);
    await bis(async () => expect((await anna.nachrichten.chat(id)).quittungenAusVon).toHaveLength(1));
    await anna.nachrichten.senden(id, "an alle");
    await bis(async () => expect(await texte(ben, id)).toEqual(["an alle"]));
    await ben.nachrichten.ansehen(id);
    await bis(async () => expect(await gelesen(anna, id)).toEqual(["an alle"]));
    ben.nachrichten.tippen(id, true);
    await bis(() => expect(anna.nachrichten.tippende(id).map((t) => t.name)).toEqual(["ben"]));
    expect(cara.nachrichten.tippende(id)).toEqual([]);
    ben.nachrichten.tippen(id, false);
  }, 60_000);
});
