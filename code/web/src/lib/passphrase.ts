// Passphrase rules and a rough strength hint (no external word lists).

export const MINDESTLAENGE = 12;

export interface Staerke {
  /** 0 = too short, 1 = weak, 2 = okay, 3 = strong. */
  stufe: 0 | 1 | 2 | 3;
  text: string;
}

/** Lowest accepted strength for a new passphrase (PC-05): „Brauchbar“. */
export const MINDESTSTUFE = 2;

/**
 * Very common passwords and password parts (German and English, lower case). Each hit counts
 * like one guess from a small list (about 10 bits) instead of its length.
 */
const HAEUFIG = [
  "passwort", "password", "kennwort", "geheim", "secret", "qwertz", "qwerty", "asdf", "yxcv", "zxcv",
  "123456", "234567", "345678", "456789", "987654", "654321", "111111", "000000", "abcdef", "abc123",
  "hallo", "hello", "willkommen", "welcome", "letmein", "iloveyou", "ichliebedich", "schatz", "liebe",
  "love", "admin", "master", "login", "test", "sommer", "summer", "winter", "fussball", "football",
  "monkey", "dragon", "sunshine", "princess", "shadow", "baseball", "superman", "batman", "pokemon",
  "schalke", "bayern", "borussia", "dortmund", "deutschland", "germany", "sicherer", "chat",
];
const BITS_PRO_TREFFER = 10;

/** Rough entropy estimate in bits from length and character classes, minus repetition. */
function bits(p: string): number {
  const klassen = [/[a-zäöüß]/, /[A-ZÄÖÜ]/, /[0-9]/, /[^A-Za-zÄÖÜäöüß0-9\s]/, /\s/];
  const vorrat = [26, 26, 10, 32, 1].reduce((s, n, i) => (klassen[i].test(p) ? s + n : s), 0);
  const verschieden = new Set(p).size;
  const laenge = Math.min(p.length, verschieden * 3);
  return laenge * Math.log2(Math.max(vorrat, 2));
}

/** Removes common passwords (case-insensitive); returns the rest and the number of hits. */
function haeufigeEntfernen(p: string): { rest: string; treffer: number } {
  let rest = p;
  let treffer = 0;
  for (const w of HAEUFIG) {
    const neu = rest.split(new RegExp(w, "iu"));
    treffer += neu.length - 1;
    rest = neu.join("");
  }
  return { rest, treffer };
}

export function staerke(p: string): Staerke {
  if (p.length < MINDESTLAENGE) {
    return { stufe: 0, text: `Mindestens ${MINDESTLAENGE} Zeichen.` };
  }
  const { rest, treffer } = haeufigeEntfernen(p);
  const b = bits(rest) + treffer * BITS_PRO_TREFFER;
  if (b < 60 && treffer > 0) return { stufe: 1, text: "Schwach – enthält ein häufiges Passwort. Nimm mehrere zufällige Wörter." };
  if (b < 60) return { stufe: 1, text: "Schwach – nimm mehrere zufällige Wörter." };
  if (b < 80) return { stufe: 2, text: "Brauchbar – ein weiteres Wort macht sie stark." };
  return { stufe: 3, text: "Stark." };
}
/** Username rule of the server: `[a-z0-9_.]{3,32}`. */
export function nameGueltig(name: string): boolean {
  return /^[a-z0-9_.]{3,32}$/.test(name);
}
