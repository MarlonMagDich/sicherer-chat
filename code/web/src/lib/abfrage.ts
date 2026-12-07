// Recall check after the generated passphrase (BA-16 T07, AE-01): proves it was saved before
// the account is created. Two different word positions and the number, in random order.

import { type Vorschlag, type Zufallsquelle, zufallsZahl } from "./passphrase";

export interface Frage {
  text: string;
  antwort: string;
}

const ORDNUNG = [
  "erste", "zweite", "dritte", "vierte", "fünfte", "sechste",
  "siebte", "achte", "neunte", "zehnte", "elfte", "zwölfte",
];

/** Questions for `v`: `woerter` distinct word positions (≥ 1) plus the number question. */
export function fragenErzeugen(v: Vorschlag, woerter = 2, quelle?: Zufallsquelle): Frage[] {
  const positionen: number[] = [];
  const anzahl = Math.min(Math.max(woerter, 1), v.woerter.length);
  while (positionen.length < anzahl) {
    const p = zufallsZahl(v.woerter.length, quelle);
    if (!positionen.includes(p)) positionen.push(p);
  }
  const fragen: Frage[] = positionen.map((p) => ({ text: `Was ist das ${ORDNUNG[p]} Wort?`, antwort: v.woerter[p] }));
  fragen.splice(zufallsZahl(fragen.length + 1, quelle), 0, { text: "Welche Zahl ist enthalten?", antwort: v.zahl });
  return fragen;
}

/** Trimmed, case-insensitive (phone keyboards capitalise on their own). */
export function antwortRichtig(f: Frage, eingabe: string): boolean {
  return eingabe.trim().toLowerCase() === f.antwort.toLowerCase();
}

/** All answers right; any empty or wrong answer fails the whole check. */
export function abfrageBestanden(fragen: Frage[], eingaben: string[]): boolean {
  return fragen.length >= 2 && fragen.every((f, i) => antwortRichtig(f, eingaben[i] ?? ""));
}
