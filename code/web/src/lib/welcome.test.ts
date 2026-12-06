// Group Welcomes are auto-accepted only from a trusted admin who created them (BA-13 PA-04).
import { readFileSync } from "node:fs";
import { beforeAll, describe, expect, it } from "vitest";
import { initSync } from "../kern/pkg/kern.js";
import { befehleErstellen, type Befehle } from "../kern/befehle";
import { b64 } from "./bytes";
import { Gruppen, welcomeAnnehmen } from "./gruppenliste";
import type { KernZugriff } from "./konto";
import { Kontakte, type JsonAblage } from "./kontakte";

function ablage(): JsonAblage {
  const m = new Map<string, unknown>();
  return {
    lesenJson: <T>(n: string) => Promise.resolve(structuredClone(m.get(n)) as T | undefined),
    schreibenJson: (n: string, w: unknown) => Promise.resolve(void m.set(n, structuredClone(w))),
  };
}

function geraet(name: string): Befehle {
  const b = befehleErstellen();
  b.neu(name);
  return b;
}

/** Real group of `ersteller` with `admins` (leaf indices) after adding `mitglieder`; returns the id. */
function gruppe(ersteller: Befehle, mitglieder: Befehle[], admins: number[]): Uint8Array {
  const g = ersteller.gruppeErstellenMitName("Bens Familie");
  ersteller.hinzufuegen(g, mitglieder.map((m) => m.schluesselpakete(1)[0]!));
  ersteller.bestaetigt(g);
  ersteller.infoSetzen(g, "Bens Familie", admins);
  ersteller.bestaetigt(g);
  return g;
}

describe("Gruppen-Welcome annehmen (PA-04)", () => {
  let anna: Befehle;
  let ben: Befehle;
  let mallory: Befehle;
  let u: Parameters<typeof welcomeAnnehmen>[0];

  beforeAll(async () => {
    initSync({ module: readFileSync(new URL("../kern/pkg/kern_bg.wasm", import.meta.url)) });
    [anna, ben, mallory] = [geraet("anna"), geraet("ben"), geraet("mallory")];
    const k = {
      rufen: ((n: keyof Befehle, ...a: unknown[]) =>
        Promise.resolve((anna[n] as (...x: unknown[]) => unknown)(...a))) as KernZugriff["rufen"],
      beenden: () => undefined,
    };
    const kontakte = new Kontakte(ablage());
    await kontakte.speichern({
      name: "ben",
      identitaet: b64(ben.identitaet()),
      zustand: "verifiziert",
      gruppe: "kontaktgruppe",
      postfach: { id: "", token: "", epoche: 0 },
      geraete: [],
      weg: "qr",
      angelegt: 0,
    });
    u = { k, kontakte, gruppen: new Gruppen(ablage()), speichern: () => Promise.resolve() };
  });

  it("Fremder legt eine Gruppe mit dem Kontakt als Admin an und lädt ein: verworfen", async () => {
    const g = gruppe(mallory, [ben], [0, 1]);
    const w = mallory.hinzufuegen(g, [anna.schluesselpakete(1)[0]!]).welcome!;
    mallory.bestaetigt(g);
    expect(await welcomeAnnehmen(u, w, new Uint8Array(32))).toBeUndefined();
    expect(anna.gruppen().map(b64)).not.toContain(b64(g));
  });

  it("Admin und Kontakt lädt ein: angenommen", async () => {
    const g = gruppe(ben, [mallory], [0]);
    const w = ben.hinzufuegen(g, [anna.schluesselpakete(1)[0]!]).welcome!;
    ben.bestaetigt(g);
    const e = await welcomeAnnehmen(u, w, new Uint8Array(32));
    expect(e?.gruppe).toBe(b64(g));
    expect(e?.mitglieder.find((m) => m.name === "ben")?.admin).toBe(true);
  });
});
