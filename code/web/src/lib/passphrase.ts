// Passphrase rules and a rough strength hint (no external word lists).

export const MINDESTLAENGE = 12;

export interface Staerke {
  /** 0 = too short, 1 = weak, 2 = okay, 3 = strong. */
  stufe: 0 | 1 | 2 | 3;
  text: string;
}

/** Rough entropy estimate in bits from length and character classes, minus repetition. */
function bits(p: string): number {
  const klassen = [/[a-zäöüß]/, /[A-ZÄÖÜ]/, /[0-9]/, /[^A-Za-zÄÖÜäöüß0-9\s]/, /\s/];
  const vorrat = [26, 26, 10, 32, 1].reduce((s, n, i) => (klassen[i].test(p) ? s + n : s), 0);
  const verschieden = new Set(p).size;
  const laenge = Math.min(p.length, verschieden * 3);
  return laenge * Math.log2(Math.max(vorrat, 2));
}

export function staerke(p: string): Staerke {
  if (p.length < MINDESTLAENGE) {
    return { stufe: 0, text: `Mindestens ${MINDESTLAENGE} Zeichen.` };
  }
  const b = bits(p);
  if (b < 60) return { stufe: 1, text: "Schwach – nimm mehrere zufällige Wörter." };
  if (b < 80) return { stufe: 2, text: "Brauchbar – ein weiteres Wort macht sie stark." };
  return { stufe: 3, text: "Stark." };
}

/** Username rule of the server: `[a-z0-9_.]{3,32}`. */
export function nameGueltig(name: string): boolean {
  return /^[a-z0-9_.]{3,32}$/.test(name);
}
