// BA-08 T09: MLS groups of 50 in the wasm core – time budget, removal, concurrent commits.
import { readFileSync } from "node:fs";
import { beforeAll, describe, expect, it } from "vitest";
import { initSync } from "./pkg/kern.js";
import { befehleErstellen, type Befehle } from "./befehle";
import type { Ausgang } from "./typen";

const text = new TextEncoder();
const lesen = (d: Uint8Array) => new TextDecoder().decode(d);

/** Time budget per commit for the creating device (ms); measured in node: create 0.6 s, add 0.25 s, remove 0.2 s. */
const BUDGET_COMMIT = 3_000;

function zeit<T>(f: () => T): [T, number] {
  const t = performance.now();
  const r = f();
  return [r, performance.now() - t];
}

describe("MLS-Gruppe mit 50 Mitgliedern (wasm)", () => {
  const geraete: Befehle[] = [];
  let g: Uint8Array;
  const zeiten: Record<string, number> = {};

  /** Applies a commit on every device in `an`. */
  function verteilen(an: Befehle[], commit: Uint8Array) {
    for (const b of an) expect(b.empfangen(g, commit, true).art).toBe("commit");
  }

  beforeAll(() => {
    initSync({ module: readFileSync(new URL("./pkg/kern_bg.wasm", import.meta.url)) });
    for (let i = 0; i < 51; i++) {
      const b = befehleErstellen();
      b.neu(`m${i}`);
      geraete.push(b);
    }
  }, 120_000);

  it("Anlegen mit 49, Hinzufügen des 50., Entfernen – jeweils im Zeitbudget", () => {
    const [a, ...rest] = geraete;
    const pakete = rest.slice(0, 48).map((b) => b.schluesselpakete(1)[0]!);
    g = a!.gruppeErstellenMitName("Fünfzig");
    let aus: Ausgang;
    [aus, zeiten.anlegen] = zeit(() => a!.hinzufuegen(g, pakete));
    a!.bestaetigt(g);
    for (const b of rest.slice(0, 48)) expect(b.beitreten(aus.welcome!)).toEqual(g);
    expect(a!.mitglieder(g)).toHaveLength(49);

    const p50 = rest[48]!.schluesselpakete(1)[0]!;
    [aus, zeiten.hinzufuegen] = zeit(() => a!.hinzufuegen(g, [p50]));
    a!.bestaetigt(g);
    verteilen(rest.slice(0, 48), aus.commit);
    expect(rest[48]!.beitreten(aus.welcome!)).toEqual(g);
    const alle = geraete.slice(0, 50);
    for (const b of alle) expect(b.mitglieder(g)).toHaveLength(50);
    expect(new Set(alle.map((b) => b.epoche(g))).size).toBe(1);

    // The admin (creator) removes m7.
    const leaf7 = a!.mitglieder(g).find((m) => m.benutzername === "m7")!.index;
    [aus, zeiten.entfernen] = zeit(() => a!.entfernen(g, [leaf7]));
    a!.bestaetigt(g);
    verteilen(alle.slice(1).filter((_, i) => i !== 6), aus.commit);
    const r7 = geraete[7]!.empfangen(g, aus.commit, true);
    expect(r7).toMatchObject({ art: "commit", entfernt: true });
    for (const b of alle.filter((_, i) => i !== 7)) expect(b.mitglieder(g)).toHaveLength(49);

    console.info(`50er-Gruppe (ms): ${JSON.stringify(zeiten, (_, v) => (typeof v === "number" ? Math.round(v) : v))}`);
    for (const t of Object.values(zeiten)) expect(t).toBeLessThan(BUDGET_COMMIT);
  }, 120_000);

  it("Entferntes Mitglied kann die nächste Epoche nicht entschlüsseln", () => {
    const nachricht = geraete[0]!.senden(g, text.encode("ohne m7"));
    const e = geraete[12]!.empfangen(g, nachricht, false);
    expect(e.art === "nachricht" && lesen(e.daten)).toBe("ohne m7");
    expect(() => geraete[7]!.empfangen(g, nachricht, false)).toThrow();
  });

  it("Konkurrierende Commits: nur der vom Server bestätigte gilt, der andere wird verworfen", () => {
    // Admin m0 removes m9 while m2 updates its own key at the same epoch.
    const [x, y] = [geraete[0]!, geraete[2]!];
    const vorher = x.epoche(g);
    const ax = x.entfernen(g, [x.mitglieder(g).find((m) => m.benutzername === "m9")!.index]);
    const ay = y.aktualisieren(g);
    expect(ax.epoche).toBe(ay.epoche);
    // Server accepts x's commit first; y learns its own was rejected.
    x.bestaetigt(g);
    y.verworfen(g);
    const andere = geraete.slice(0, 50).filter((_, i) => ![0, 7, 9].includes(i));
    verteilen(andere, ax.commit);
    expect(geraete[9]!.empfangen(g, ax.commit, true)).toMatchObject({ art: "commit", entfernt: true });
    // The losing commit references a stale epoch and is refused everywhere.
    for (const b of [geraete[0]!, geraete[1]!, geraete[20]!]) expect(() => b.empfangen(g, ay.commit, true)).toThrow();
    for (const b of [x, ...andere]) expect(b.epoche(g)).toBe(vorher + 1);
    expect(y.mitglieder(g)).toHaveLength(48);
    // y retries on the new epoch; everyone converges.
    const neu = y.aktualisieren(g);
    y.bestaetigt(g);
    verteilen([x, ...andere].filter((b) => b !== y), neu.commit);
    const nachricht = y.senden(g, text.encode("weiter"));
    const e = geraete[0]!.empfangen(g, nachricht, false);
    expect(e.art === "nachricht" && lesen(e.daten)).toBe("weiter");
    expect(geraete[0]!.mitglieder(g)).toHaveLength(48);
  }, 120_000);
});
