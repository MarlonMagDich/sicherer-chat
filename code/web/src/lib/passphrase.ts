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
  return Math.min(laenge * Math.log2(Math.max(vorrat, 2)), wortBits(p));
}

/** Bits per word-like chunk of letters (≈ a 32 000-word vocabulary; PC2-01). */
const BITS_PRO_WORT = 15;
const ZEICHEN_PRO_WORT = 6;

/**
 * Estimate as if letters were dictionary words (PC2-01): each letter run counts per started
 * 6 letters as one word, plus a bit for capitals, never more than random letters would give;
 * digits count per digit (a year 19xx/20xx as one guess of ~7 bits), other characters ~5 bits.
 */
function wortBits(p: string): number {
  let b = 0;
  for (const [t] of p.matchAll(/[A-Za-zÄÖÜäöüß]+|[0-9]+|\s+|[^A-Za-zÄÖÜäöüß0-9\s]/g)) {
    if (/^[0-9]/.test(t)) b += /^(19|20)[0-9]{2}$/.test(t) ? 7 : t.length * Math.log2(10);
    else if (/^\s/.test(t)) b += 1;
    else if (/^[^A-Za-zÄÖÜäöüß]/.test(t)) b += 5;
    else {
      const gross = (t.match(/[A-ZÄÖÜ]/g) ?? []).length;
      const gemischt = gross > 0 && gross < t.length;
      const laenge = Math.min(t.length, new Set(t.toLowerCase()).size * 3);
      const zufaellig = laenge * Math.log2(gemischt ? 52 : 26);
      const woerter = Math.ceil(laenge / ZEICHEN_PRO_WORT) * BITS_PRO_WORT + Math.min(gross, 2);
      b += Math.min(woerter, zufaellig);
    }
  }
  return b;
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
