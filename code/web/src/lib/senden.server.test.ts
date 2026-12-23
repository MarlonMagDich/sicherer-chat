// Optimistic sending (AE-23): the message is there at once, the network follows.
import { afterAll, beforeAll, describe, expect, it, vi } from "vitest";
import { ApiFehler } from "./api";
import { serverStarten, verbinden, type Client, type Testserver } from "./testserver";

let s: Testserver;
let anna: Client;
let ben: Client;
let g = "";
const bis = (f: () => Promise<void>) => vi.waitFor(f, { timeout: 8000, interval: 50 });
const liste = async (c: Client) => (await c.nachrichten.chat(g)).nachrichten;

beforeAll(async () => {
  s = await serverStarten();
  anna = await s.client("anna");
  ben = await s.client("ben");
  g = await verbinden(anna, ben);
  for (const c of [anna, ben]) await c.chatsAbholen();
}, 60_000);
afterAll(() => s?.beenden());

describe("Optimistisches Senden", () => {
  it("zeigt Nachrichten sofort, auch während das Netz hängt, und hält die Reihenfolge", async () => {
    const echt = anna.relais.bind(anna);
    let los = () => {};
    const haengt = new Promise<void>((ok) => (los = ok));
    anna.relais = async () => {
      await haengt;
      return echt();
    };
    await anna.nachrichten.einreihen(g, "eins");
    await anna.nachrichten.einreihen(g, "zwei");
    expect((await liste(anna)).map((n) => [n.text, n.zustand])).toEqual([
      ["eins", "wird_gesendet"],
      ["zwei", "wird_gesendet"],
    ]);
    anna.relais = echt;
    los();
    await bis(async () => expect((await liste(ben)).map((n) => n.text)).toEqual(["eins", "zwei"]));
    await bis(async () => expect((await liste(anna)).some((n) => n.zustand === "wird_gesendet")).toBe(false));
  }, 20_000);

  it("Datei erscheint vor dem Hochladen; Text danach wartet nicht auf sie", async () => {
    const echt = anna.api.dateiHochladen.bind(anna.api);
    let los = () => {};
    const haengt = new Promise<void>((ok) => (los = ok));
    const spion = vi.spyOn(anna.api, "dateiHochladen").mockImplementation(async (...a) => {
      await haengt;
      return echt(...a);
    });
    const inhalt = new Uint8Array([1, 2, 3, 4]);
    const n = await anna.nachrichten.dateiEinreihen(g, { name: "a.txt", typ: "text/plain", inhalt }, "Anbei");
    expect(n).toMatchObject({ hochladen: true, zustand: "wird_gesendet", datei: { name: "a.txt", groesse: 4 } });
    expect(await anna.nachrichten.dateiLaden(g, n.id)).toEqual(inhalt);
    await anna.nachrichten.einreihen(g, "schon weiter");
    await bis(async () => expect((await liste(ben)).at(-1)?.text).toBe("schon weiter"));
    expect((await liste(ben)).some((x) => x.id === n.id)).toBe(false);
    los();
    await bis(async () => expect((await liste(ben)).find((x) => x.id === n.id)?.text).toBe("Anbei"));
    expect(await ben.nachrichten.dateiLaden(g, n.id)).toEqual(inhalt);
    expect(spion).toHaveBeenCalledOnce();
    spion.mockRestore();
  }, 20_000);

  it("endgültig abgelehnt: Fehler statt ewigem Senden, „Erneut senden“ schickt sie", async () => {
    const spion = vi.spyOn(anna.api, "dateiHochladen").mockRejectedValueOnce(new ApiFehler("zu_gross", 413));
    const n = await anna.nachrichten.dateiEinreihen(g, { name: "b", typ: "", inhalt: new Uint8Array([9]) });
    await bis(async () => expect(n.fehler).toBe(true));
    await anna.nachrichten.ausgang(g);
    expect(spion).toHaveBeenCalledOnce();
    await anna.nachrichten.erneutSenden(g, n.id);
    await bis(async () => expect((await liste(ben)).some((x) => x.id === n.id)).toBe(true));
    spion.mockRestore();
  }, 20_000);
});
