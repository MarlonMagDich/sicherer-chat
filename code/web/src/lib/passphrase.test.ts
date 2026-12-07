import { describe, expect, it } from "vitest";
import { MINDESTSTUFE, staerke } from "./passphrase";

describe("passphrase (PC-05)", () => {
  it("weak or common passphrases stay below the accepted level", () => {
    for (const p of ["kurz", "aaaaaaaaaaaaaaaa", "Passwort123456", "password1234!", "qwertz123456", "ichliebedich2024", "Sommer2024Sommer"]) {
      expect(staerke(p).stufe, p).toBeLessThan(MINDESTSTUFE);
    }
    expect(staerke("Passwort123456").text).toMatch(/häufiges Passwort/);
  });

  it("PC2-01: single dictionary words and short phrases are not rated by length alone", () => {
    for (const p of ["Schmetterling1", "Ichbinmarlon", "Donaudampfschiff", "Gartenzwerg2023!"]) {
      expect(staerke(p).stufe, p).toBeLessThan(MINDESTSTUFE);
    }
  });

  it("several random words are accepted", () => {
    for (const p of ["eine lange Passphrase", "Pferd Tisch blau Wolke", "Kaktus-Regen-Spiegel 7"]) {
      expect(staerke(p).stufe, p).toBeGreaterThanOrEqual(MINDESTSTUFE);
    }
  });
});
