import { describe, expect, it } from "vitest";
import type { Mitglied } from "../kern";
import { b64 } from "./bytes";
import type { KernZugriff } from "./konto";
import { bestaetigen, Kontakte, pausiert, type JsonAblage, type Kontakt } from "./kontakte";
import { schluesselPruefen } from "./schluesselwechsel";

const bytes = (n: number) => new Uint8Array(4).fill(n);
const SELBST = bytes(1);
const BERT = bytes(2);
const FREMD = bytes(3);

function mitglied(identitaet: Uint8Array, geraet: number, schluessel: number): Mitglied {
  return {
    index: geraet,
    benutzername: "bert",
    admin: false,
    geraetId: bytes(geraet),
    geraetSchluessel: bytes(schluessel),
    identitaet,
  };
}

function kern(mitglieder: () => Mitglied[]): KernZugriff {
  const rufen = (async (b: string) => (b === "identitaet" ? SELBST : mitglieder())) as unknown as KernZugriff["rufen"];
  return { rufen, beenden: () => undefined };
}

class Ablage implements JsonAblage {
  d = new Map<string, unknown>();
  async lesenJson<T>(n: string) {
    return structuredClone(this.d.get(n)) as T | undefined;
  }
  async schreibenJson(n: string, w: unknown) {
    this.d.set(n, structuredClone(w));
  }
}

const basis = (): Kontakt => ({
  name: "bert",
  identitaet: b64(BERT),
  zustand: "verifiziert",
  gruppe: "Z2c",
  postfach: { id: "p", token: "t", epoche: 1 },
  geraete: [{ id: b64(bytes(10)), schluessel: b64(bytes(20)) }],
  weg: "qr",
  angelegt: 0,
});

describe("Schlüsselwechsel", () => {
  it("unverändert: nichts passiert; eigene Geräte zählen nicht", async () => {
    const k = basis();
    const r = await schluesselPruefen(
      kern(() => [mitglied(SELBST, 1, 9), mitglied(SELBST, 5, 9), mitglied(BERT, 10, 20)]),
      new Kontakte(new Ablage()),
      k,
    );
    expect(r).toBe(k);
  });

  it("weiteres Gerät derselben Identität wird gemerkt, kein Wechsel", async () => {
    const r = await schluesselPruefen(
      kern(() => [mitglied(SELBST, 1, 9), mitglied(BERT, 10, 20), mitglied(BERT, 11, 21)]),
      new Kontakte(new Ablage()),
      basis(),
    );
    expect(r.zustand).toBe("verifiziert");
    expect(r.geraete.length).toBe(2);
  });

  it("andere Identität (nicht mitsigniertes Gerät) → pausiert bis Bestätigen, dann neu verifizieren", async () => {
    let m = [mitglied(SELBST, 1, 9), mitglied(FREMD, 12, 22)];
    const s = new Kontakte(new Ablage());
    const r = await schluesselPruefen(
      kern(() => m),
      s,
      await s.speichern(basis()),
    );
    expect(r.zustand).toBe("schluessel_geaendert");
    expect(r.vorher).toBe("verifiziert");
    expect(pausiert(r)).toBe(true);
    expect((await s.zuGruppe("Z2c"))?.zustand).toBe("schluessel_geaendert");
    const b = await schluesselPruefen(
      kern(() => m),
      s,
      bestaetigen(r),
    );
    expect(b.zustand).toBe("unverifiziert");
    expect(b.identitaet).toBe(b64(FREMD));
    expect(b.geraete).toEqual([{ id: b64(bytes(12)), schluessel: b64(bytes(22)) }]);
    m = [mitglied(SELBST, 1, 9), mitglied(FREMD, 12, 22), mitglied(BERT, 10, 20)];
    expect(
      (
        await schluesselPruefen(
          kern(() => m),
          s,
          b,
        )
      ).zustand,
    ).toBe("schluessel_geaendert");
  });

  it("bekanntes Gerät mit anderem Schlüssel → Wechsel", async () => {
    const r = await schluesselPruefen(
      kern(() => [mitglied(BERT, 10, 99)]),
      new Kontakte(new Ablage()),
      { ...basis(), zustand: "unverifiziert" },
    );
    expect(r.zustand).toBe("schluessel_geaendert");
    expect(r.vorher).toBe("unverifiziert");
  });
});
