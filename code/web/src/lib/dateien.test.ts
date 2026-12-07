import { describe, expect, it } from "vitest";
import {
  dateiinfoLesen,
  dateinameSauber,
  DateiFehler,
  entschluesseln,
  groessePruefen,
  MAX_DATEI,
  STUECK,
  verschluesseln,
} from "./dateien";

const muster = (n: number) => {
  const d = new Uint8Array(n);
  for (let i = 0; i < n; i++) d[i] = (i * 31 + 7) & 0xff;
  return d;
};

describe("dateien", () => {
  it("Rundreise klein: gepolstert auf 256 KiB, Schlüssel und Hash je Datei neu", async () => {
    const inhalt = muster(1000);
    const a = await verschluesseln(inhalt);
    const b = await verschluesseln(inhalt);
    expect(a.blob.length).toBe(STUECK + 16);
    expect(a.schluessel).not.toEqual(b.schluessel);
    expect(a.hash).not.toEqual(b.hash);
    expect(await entschluesseln(a.blob, a.schluessel, a.hash)).toEqual(inhalt);
  });

  it("Rundreise 25 MB (Obergrenze)", async () => {
    const inhalt = muster(MAX_DATEI);
    const { blob, schluessel, hash } = await verschluesseln(inhalt);
    expect(blob.length % (STUECK + 16)).toBe(0);
    expect(blob.length).toBeLessThanOrEqual(25 * 1024 * 1024 + 512 * 1024); // server MAX_DATEI
    const zurueck = await entschluesseln(blob, schluessel, hash);
    expect(zurueck.length).toBe(MAX_DATEI);
    expect(Buffer.compare(zurueck, inhalt)).toBe(0); // toEqual walks 26 M elements (minutes)
  }, 60_000);

  it("über 25 MB wird mit deutscher Meldung abgelehnt", async () => {
    expect(() => groessePruefen(MAX_DATEI + 1)).toThrow(/höchstens 25 MB/);
    await expect(verschluesseln(new Uint8Array(MAX_DATEI + 1))).rejects.toBeInstanceOf(DateiFehler);
    expect(() => groessePruefen(0)).toThrow("Die Datei ist leer.");
  });

  it("verändert, gekürzt oder falscher Schlüssel → Fehler", async () => {
    const inhalt = muster(STUECK * 2);
    const { blob, schluessel, hash } = await verschluesseln(inhalt);
    const kaputt = blob.slice();
    kaputt[10]! ^= 1;
    await expect(entschluesseln(kaputt, schluessel, hash)).rejects.toThrow("beschädigt oder wurde verändert");
    // Truncated to the first chunk with a matching hash: the last-flag catches it.
    const kurz = blob.slice(0, STUECK + 16);
    const kurzHash = new Uint8Array(await crypto.subtle.digest("SHA-256", kurz));
    await expect(entschluesseln(kurz, schluessel, kurzHash)).rejects.toThrow("nicht entschlüsselt");
    const anderer = new Uint8Array(32);
    await expect(entschluesseln(blob, anderer, hash)).rejects.toThrow("nicht entschlüsselt");
  });

  it("Dateiinfo aus der Nachricht wird geprüft", () => {
    const k = "A".repeat(43);
    const gut = { ref: k, schluessel: k, hash: k, name: "a.png", typ: "image/png", groesse: 10 };
    expect(dateiinfoLesen(gut)).toEqual(gut);
    expect(dateiinfoLesen({ ...gut, groesse: MAX_DATEI + 1 })).toBeUndefined();
    expect(dateiinfoLesen({ ...gut, schluessel: "AAAA" })).toBeUndefined();
    // Only small inline JPEG/WebP thumbnails; anything else is dropped (never a URL).
    expect(dateiinfoLesen({ ...gut, vorschau: "https://example.org/x.png" })?.vorschau).toBeUndefined();
    expect(dateiinfoLesen({ ...gut, vorschau: "data:image/jpeg;base64,AAAA" })?.vorschau).toBe("data:image/jpeg;base64,AAAA");
    expect(dateinameSauber("../../etc/passwd")).toBe("_.._etc_passwd");
    expect(dateinameSauber("")).toBe("datei");
    // PC-10: bidi and zero-width characters are removed.
    expect(dateinameSauber("Rechnung\u202Efdp.exe")).toBe("Rechnungfdp.exe");
    expect(dateinameSauber("a\u200B\u2066b\u2069\uFEFF.txt\u0085")).toBe("ab.txt_");
  });
});
