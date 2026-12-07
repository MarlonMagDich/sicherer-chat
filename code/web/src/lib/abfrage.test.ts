import { describe, expect, it } from "vitest";
import { abfrageBestanden, antwortRichtig, fragenErzeugen } from "./abfrage";
import { passphraseErzeugen } from "./passphrase";

describe("Abfrage der Passphrase (BA-16 T07)", () => {
  it("mindestens zwei Fragen, verschiedene Wortpositionen und die Zahl", () => {
    for (let i = 0; i < 50; i++) {
      const v = passphraseErzeugen();
      const f = fragenErzeugen(v);
      expect(f.length).toBeGreaterThanOrEqual(2);
      expect(f.filter((x) => x.text === "Welche Zahl ist enthalten?")).toEqual([{ text: "Welche Zahl ist enthalten?", antwort: v.zahl }]);
      const wortFragen = f.filter((x) => x.text.endsWith("Wort?"));
      expect(new Set(wortFragen.map((x) => x.text)).size).toBe(2);
      for (const w of wortFragen) {
        const ordnung = ["erste", "zweite", "dritte", "vierte", "fünfte", "sechste", "siebte", "achte", "neunte", "zehnte", "elfte", "zwölfte"];
        const p = ordnung.findIndex((o) => w.text === `Was ist das ${o} Wort?`);
        expect(w.antwort).toBe(v.woerter[p]);
      }
    }
  });

  it("richtige Antworten bestehen, falsche oder leere nicht", () => {
    const v = { woerter: ["Apfel", "Birne", "Kirsche", "Tisch", "Stuhl", "Lampe", "Regal", "Ofen", "Wolke", "Regen", "Sturm", "Blitz"], zahl: "42", text: "" };
    const f = fragenErzeugen(v);
    const richtig = f.map((x) => ` ${x.antwort.toLowerCase()} `);
    expect(abfrageBestanden(f, richtig)).toBe(true);
    expect(abfrageBestanden(f, richtig.map((r, i) => (i === 0 ? "falsch" : r)))).toBe(false);
    expect(abfrageBestanden(f, richtig.slice(1))).toBe(false);
    expect(abfrageBestanden(f.slice(0, 1), richtig.slice(0, 1))).toBe(false);
    expect(antwortRichtig({ text: "Welche Zahl ist enthalten?", antwort: "42" }, "4")).toBe(false);
  });
});
