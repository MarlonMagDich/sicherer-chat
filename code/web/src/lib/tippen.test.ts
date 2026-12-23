// Typing state (AE-23): expiry, throttling, idle stop.
import { describe, expect, it } from "vitest";
import { ABLAUF_MS, ABSTAND_MS, AUFFRISCHEN_MS, LEERLAUF_MS, Tippzustand } from "./tippen";

describe("Tippanzeige", () => {
  it("läuft nach 6 s ab und endet mit Stopp", () => {
    const z = new Tippzustand();
    expect(z.anwenden("c", "b", "Ben", true, 1000)).toBe(true);
    z.anwenden("c", "a", "Anna", true, 2000);
    expect(z.tippende("c", 2000).map((t) => t.name)).toEqual(["Anna", "Ben"]);
    expect(z.tippende("c", 1000 + ABLAUF_MS).map((t) => t.name)).toEqual(["Anna"]);
    expect(z.anwenden("c", "a", "", false, 2100)).toBe(true);
    expect(z.anwenden("c", "a", "", false, 2100)).toBe(false);
    expect(z.tippende("andere", 2000)).toEqual([]);
  });

  it("drosselt, wiederholt beim Weitertippen und holt den Stopp nach", () => {
    const z = new Tippzustand();
    z.eingabe("c", false, 0);
    expect(z.sendenFaellig("c", 0)).toBeUndefined(); // no stop without a start
    expect(z.warten("c", 0)).toBeUndefined();
    z.eingabe("c", true, 0);
    expect(z.sendenFaellig("c", 0)).toBe(true);
    expect(z.sendenFaellig("c", 1000)).toBeUndefined();
    expect(z.warten("c", 1000)).toBe(AUFFRISCHEN_MS - 1000);
    expect(z.sendenFaellig("c", AUFFRISCHEN_MS)).toBe(true);
    z.eingabe("c", false, 5000);
    const ende = AUFFRISCHEN_MS + ABSTAND_MS;
    expect(z.sendenFaellig("c", 5000)).toBeUndefined();
    expect(z.warten("c", 5000)).toBe(ende - 5000);
    expect(z.sendenFaellig("c", ende)).toBe(false);
    expect(z.warten("c", ende)).toBeUndefined();
  });

  it("ohne Eingabe gilt Tippen nach 10 s als beendet", () => {
    const z = new Tippzustand();
    z.eingabe("c", true, 0);
    for (const t of [0, 4000, 8000]) expect(z.sendenFaellig("c", t)).toBe(true);
    expect(z.sendenFaellig("c", LEERLAUF_MS)).toBeUndefined();
    expect(z.sendenFaellig("c", 8000 + ABSTAND_MS)).toBe(false);
    expect(z.warten("c", 12_000)).toBeUndefined();
  });
});
