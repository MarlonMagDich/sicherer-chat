import { describe, expect, it, vi } from "vitest";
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

describe("passphraseErzeugen (BA-16 T06)", () => {
  it("12 großgeschriebene Wörter und eine Zahl, stark genug", async () => {
    const { passphraseErzeugen, VORSCHLAG_WOERTER } = await import("./passphrase");
    for (let i = 0; i < 50; i++) {
      const v = passphraseErzeugen();
      expect(v.woerter).toHaveLength(VORSCHLAG_WOERTER);
      for (const w of v.woerter) expect(w).toMatch(/^[A-Z][a-z]+$/);
      expect(v.zahl).toMatch(/^[1-9][0-9]$/);
      const teile = v.text.split(" ");
      expect(teile).toHaveLength(VORSCHLAG_WOERTER + 1);
      expect(teile.filter((t) => t !== v.zahl)).toEqual(v.woerter);
      expect(staerke(v.text).stufe).toBe(3);
    }
  });

  it("Wortliste: eindeutig, nur ASCII-Buchstaben, groß genug für > 100 Bit", async () => {
    const { WOERTER } = await import("./woerter");
    expect(new Set(WOERTER.map((w) => w.toLowerCase())).size).toBe(WOERTER.length);
    for (const w of WOERTER) expect(w).toMatch(/^[A-Z][a-z]{2,10}$/);
    expect(12 * Math.log2(WOERTER.length)).toBeGreaterThan(100);
  });

  it("zufallsZahl verwirft Werte oberhalb der Grenze (kein Modulo-Bias)", async () => {
    const { zufallsZahl } = await import("./passphrase");
    const werte = [2 ** 32 - 1, 7];
    const quelle = (a: Uint32Array<ArrayBuffer>) => ((a[0] = werte.shift()!), a);
    expect(zufallsZahl(10, quelle)).toBe(7);
    expect(() => zufallsZahl(0)).toThrow();
  });

  it("nutzt crypto.getRandomValues", async () => {
    const { passphraseErzeugen } = await import("./passphrase");
    const spion = vi.spyOn(crypto, "getRandomValues");
    passphraseErzeugen();
    expect(spion).toHaveBeenCalled();
    spion.mockRestore();
  });
});
