// Rules of „Lesebestätigungen“ (AE-23): coupling, explicit ids, groups per member.
import { describe, expect, it } from "vitest";
import { inhaltKodieren, inhaltLesen, MAX_GELESEN_BIS, type Chat, type Inhalt, type Nachricht, type Teilnahme } from "./inhalt";
import {
  ansagen,
  eigenAn,
  geleseneIds,
  gelesenAnwenden,
  gelesenEinreihen,
  sendenErlaubt,
  umschalten,
} from "./quittungen";

const id = (n: number) => `${String(n).padStart(21, "A")}A`;
const n = (nr: number, eigen: boolean, angesehen = true): Nachricht => ({
  id: id(nr),
  eigen,
  text: "",
  zeit: nr,
  empfangen: nr,
  ...(angesehen ? { angesehen: nr } : {}),
});
const chat = (nachrichten: Nachricht[], mehr: Partial<Chat> = {}): Chat => ({
  v: 1, gruppe: "g", leser: "l", nachrichten, eigeneSeqs: [], aktivitaet: 0, quittungenBekannt: [], ...mehr,
});
const kontakt = { postfach: {}, pausiert: false, kontakt: { identitaet: "ben", name: "Ben" } } as unknown as Teilnahme;
const gruppe = {
  postfach: {},
  pausiert: false,
  gruppe: { mitglieder: [{ identitaet: "ich", eigen: true }, { identitaet: "ben" }, { identitaet: "cara" }] },
} as unknown as Teilnahme;
const g = (an: boolean, ...bis: string[]) =>
  ({ v: 2, art: "gelesen", id: id(99), zeit: 1, an, ...(bis.length ? { bis } : {}) }) as Extract<Inhalt, { art: "gelesen" }>;
const queue = (c: Chat) => (c.steuerAusgang ?? []).map((i) => (i.art === "gelesen" ? [i.an, i.bis] : [i.art]));

describe("Lesebestätigungen", () => {
  it("Schalter: Chat vor allgemein", () => {
    expect(eigenAn({ global: true, chats: {} }, "g")).toBe(true);
    expect(eigenAn({ global: true, chats: { g: false } }, "g")).toBe(false);
    expect(eigenAn({ global: false, chats: { g: true } }, "g")).toBe(true);
  });

  it("neuer Chat: erst nach der Ansage des Kontakts werden nur angesehene Nachrichten gemeldet", () => {
    const c = chat([n(1, false), n(2, false, false), n(3, true)]);
    ansagen(c, true, 5);
    expect(gelesenEinreihen(c, kontakt, true, 5)).toBe(false);
    expect(gelesenAnwenden(c, kontakt, "ben", g(true), true, 6)).toBe(true);
    expect(queue(c)).toEqual([[true, undefined], [true, [id(1)]]]);
    // Reported once only.
    expect(gelesenEinreihen(c, kontakt, true, 7)).toBe(false);
  });

  it("alter Chat ohne bekannte Einstellung sendet, bis der Kontakt „aus“ meldet", () => {
    const c = chat([n(1, false)], { quittungenBekannt: undefined });
    expect(gelesenEinreihen(c, kontakt, true, 5)).toBe(true);
    gelesenAnwenden(c, kontakt, "ben", g(false), true, 6);
    expect(queue(c)).toEqual([]); // the queued position is withdrawn
    expect(sendenErlaubt(c, kontakt, true)).toBe(false);
    gelesenAnwenden(c, kontakt, "ben", g(true), true, 7);
    expect(queue(c)).toEqual([[true, [id(1)]]]); // reported again
  });

  it("eine Seite aus: beide sehen nichts", () => {
    const c = chat([n(1, true), n(2, true)]);
    gelesenAnwenden(c, kontakt, "ben", g(true, id(1)), true, 1);
    expect([...geleseneIds(c, kontakt, true)]).toEqual([id(1)]);
    expect(geleseneIds(c, kontakt, false).size).toBe(0);
    gelesenAnwenden(c, kontakt, "ben", g(false), true, 2);
    expect(geleseneIds(c, kontakt, true).size).toBe(0);
    // Own side off: incoming positions are ignored, the stored state is dropped.
    const d = chat([n(1, true)]);
    gelesenAnwenden(d, kontakt, "ben", g(true, id(1)), true, 1);
    umschalten(d, kontakt, false, true, 2);
    expect(d.gelesenDurch).toBeUndefined();
    expect(queue(d)).toEqual([[false, undefined]]);
    gelesenAnwenden(d, kontakt, "ben", g(true, id(1)), false, 3);
    expect(d.gelesenDurch).toBeUndefined();
  });

  it("wieder an: Ansage ohne Position, dann alles Angesehene erneut", () => {
    const c = chat([{ ...n(1, false), gemeldet: true }], { quittungenBekannt: ["ben"] });
    umschalten(c, kontakt, true, true, 9);
    expect(queue(c)).toEqual([[true, undefined], [true, [id(1)]]]);
    // Switched on another own device: that one announces.
    const d = chat([{ ...n(1, false), gemeldet: true }], { quittungenBekannt: ["ben"] });
    umschalten(d, kontakt, true, false, 9);
    expect(queue(d)).toEqual([]);
  });

  it("Gruppe: gelesen, wenn alle mit eingeschalteten Bestätigungen gelesen haben", () => {
    const c = chat([n(1, true)]);
    gelesenAnwenden(c, gruppe, "ben", g(true, id(1)), true, 1);
    expect(geleseneIds(c, gruppe, true).has(id(1))).toBe(true); // cara unknown: holds nothing back
    gelesenAnwenden(c, gruppe, "cara", g(true), true, 2);
    expect(geleseneIds(c, gruppe, true).size).toBe(0);
    gelesenAnwenden(c, gruppe, "cara", g(false), true, 3);
    expect(geleseneIds(c, gruppe, true).has(id(1))).toBe(true);
    expect(sendenErlaubt(c, gruppe, true)).toBe(true);
    gelesenAnwenden(c, gruppe, "ben", g(false), true, 4);
    expect(sendenErlaubt(c, gruppe, true)).toBe(false);
  });

  it("viele Nachrichten: mehrere Pakete mit höchstens 256 Kennungen", () => {
    const c = chat(Array.from({ length: 300 }, (_, i) => n(i, false)), { quittungenBekannt: ["ben"] });
    gelesenEinreihen(c, kontakt, true, 1);
    expect(c.steuerAusgang!.map((i) => (i.art === "gelesen" ? i.bis!.length : 0))).toEqual([256, 44]);
  });
});

describe("Format der Signale (docs/protokoll.md)", () => {
  const lesen = (o: object) => inhaltLesen(new TextEncoder().encode(JSON.stringify(o)));
  const basis = { v: 2, id: id(1), zeit: 1 };

  it("liest, was es schreibt", () => {
    for (const i of [g(true), g(true, id(1), id(2)), g(false), { ...basis, art: "tippt", tippt: true, an: true } as Inhalt]) {
      expect(inhaltLesen(inhaltKodieren(i))).toEqual(i);
    }
  });

  it("lehnt Unpassendes ab", () => {
    expect(lesen({ ...basis, art: "gelesen", an: true, bis: null })).toEqual({ ...basis, art: "gelesen", an: true });
    for (const o of [
      { ...basis, art: "gelesen" },
      { ...basis, art: "gelesen", an: false, bis: [id(1)] },
      { ...basis, art: "gelesen", an: true, bis: ["kurz"] },
      { ...basis, art: "gelesen", an: true, bis: Array(MAX_GELESEN_BIS + 1).fill(id(1)) },
      { ...basis, v: 1, art: "gelesen", an: true },
      { ...basis, art: "tippt", an: true },
      { ...basis, art: "text", text: "x", einmal: true },
    ]) {
      expect(lesen(o)).toBeUndefined();
    }
  });
});
