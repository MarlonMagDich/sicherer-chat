// Own-device Welcomes are joined only when an own device signed them (BA-13 PA2-01).
import { readFileSync } from "node:fs";
import { beforeAll, describe, expect, it } from "vitest";
import { initSync } from "../kern/pkg/kern.js";
import { befehleErstellen, type Befehle } from "../kern/befehle";
import { b64 } from "./bytes";
import { eigenesWelcomeBeitreten } from "./eigeneswelcome";
import type { KernZugriff } from "./konto";

function zugriff(b: Befehle): KernZugriff {
  return {
    rufen: ((n: keyof Befehle, ...a: unknown[]) =>
      Promise.resolve((b[n] as (...x: unknown[]) => unknown)(...a))) as KernZugriff["rufen"],
    beenden: () => undefined,
  };
}

describe("Welcome eines eigenen Geräts (PA2-01)", () => {
  let anna1: Befehle;
  let anna2: Befehle;
  let mallory: Befehle;

  beforeAll(() => {
    initSync({ module: readFileSync(new URL("../kern/pkg/kern_bg.wasm", import.meta.url)) });
    anna1 = befehleErstellen();
    anna1.neu("anna");
    mallory = befehleErstellen();
    mallory.neu("mallory");
    // Second device of the same account via the real linking path.
    anna2 = befehleErstellen();
    const c = anna2.kopplungStarten();
    anna2.kopplungAbschliessen(anna1.kopplungVerschliessen(c.code, new Uint8Array([1])));
  });

  it("Fremde Gruppe unter der angekündigten Gruppen-Id: verworfen", async () => {
    const g = mallory.gruppeErstellenMitName("Familie");
    const w = mallory.hinzufuegen(g, [anna2.schluesselpakete(1)[0]!]).welcome!;
    mallory.bestaetigt(g);
    const r = await eigenesWelcomeBeitreten(zugriff(anna2), { art: "gruppe", gruppe: b64(g) }, w);
    expect(r.ok).toBe(false);
  });

  it("Fremde Kopie mit dem eigenen ersten Gerät als Mitglied: verworfen", async () => {
    const g = mallory.gruppeErstellen();
    mallory.hinzufuegen(g, [anna1.schluesselpakete(1)[0]!]);
    mallory.bestaetigt(g);
    const w = mallory.hinzufuegen(g, [anna2.schluesselpakete(1)[0]!]).welcome!;
    mallory.bestaetigt(g);
    const r = await eigenesWelcomeBeitreten(zugriff(anna2), { art: "kontakt", gruppe: b64(g) }, w);
    expect(r.ok).toBe(false);
  });

  it("Welcome vom eigenen Gerät mit passender Id: angenommen, sonst verworfen", async () => {
    const g = anna1.gruppeErstellen();
    const w = anna1.hinzufuegen(g, [anna2.schluesselpakete(2)[0]!]).welcome!;
    anna1.bestaetigt(g);
    expect((await eigenesWelcomeBeitreten(zugriff(anna2), { art: "konto", gruppe: b64(g) }, w)).ok).toBe(true);
    const g2 = anna1.gruppeErstellen();
    const w2 = anna1.hinzufuegen(g2, [anna2.schluesselpakete(1)[0]!]).welcome!;
    anna1.bestaetigt(g2);
    expect((await eigenesWelcomeBeitreten(zugriff(anna2), { art: "konto", gruppe: "andere" }, w2)).ok).toBe(false);
  });
});
