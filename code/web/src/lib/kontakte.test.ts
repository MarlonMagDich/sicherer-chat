import { describe, expect, it } from "vitest";
import {
  Kontakte,
  bestaetigen,
  identitaetTeilen,
  pausiert,
  schluesselGeaendert,
  sicherheitsQrKodieren,
  sicherheitsQrLesen,
  verifizieren,
  type JsonAblage,
  type Kontakt,
} from "./kontakte";

function kontakt(teil: Partial<Kontakt> = {}): Kontakt {
  return {
    name: "bert",
    identitaet: "alt",
    zustand: "unverifiziert",
    gruppe: "g1",
    postfach: { id: "p", token: "t", epoche: 1 },
    geraete: [{ id: "d1", schluessel: "s1" }],
    weg: "name",
    angelegt: 0,
    ...teil,
  };
}

class Ablage implements JsonAblage {
  daten = new Map<string, string>();
  async lesenJson<T>(n: string): Promise<T | undefined> {
    const v = this.daten.get(n);
    return v === undefined ? undefined : (JSON.parse(v) as T);
  }
  async schreibenJson(n: string, w: unknown): Promise<void> {
    this.daten.set(n, JSON.stringify(w));
  }
}

describe("Kontaktzustand", () => {
  it("unverifiziert → verifiziert", () => {
    expect(verifizieren(kontakt()).zustand).toBe("verifiziert");
    expect(verifizieren(kontakt({ zustand: "verifiziert" })).zustand).toBe("verifiziert");
  });

  it("jeder Zustand → schluessel_geaendert, pausiert bis Bestätigen", () => {
    for (const z of ["unverifiziert", "verifiziert"] as const) {
      const g = schluesselGeaendert(kontakt({ zustand: z }), "neu");
      expect(g.zustand).toBe("schluessel_geaendert");
      expect(g.vorher).toBe(z);
      expect(pausiert(g)).toBe(true);
      expect(() => verifizieren(g)).toThrow();
      const b = bestaetigen(g);
      // Verified contacts must re-verify: acknowledging always lands in unverifiziert.
      expect(b.zustand).toBe("unverifiziert");
      expect(b.identitaet).toBe("neu");
      expect(b.neueIdentitaet).toBeUndefined();
      expect(pausiert(b)).toBe(false);
    }
    const zweimal = schluesselGeaendert(schluesselGeaendert(kontakt({ zustand: "verifiziert" }), "a"), "b");
    expect(zweimal.vorher).toBe("verifiziert");
    expect(zweimal.neueIdentitaet).toBe("b");
  });

  it("Bestätigen ohne Änderung ändert nichts", () => {
    const k = kontakt({ zustand: "verifiziert" });
    expect(bestaetigen(k)).toBe(k);
  });
});

describe("Kontakte", () => {
  it("speichert, sucht lokal und entfernt", async () => {
    const a = new Ablage();
    const s = new Kontakte(a);
    await s.speichern(kontakt({ name: "Zora", gruppe: "g2" }));
    await s.speichern(kontakt({ name: "anna", gruppe: "g1" }));
    expect((await s.alle()).map((k) => k.name)).toEqual(["anna", "Zora"]);
    expect((await s.suchen("zo")).map((k) => k.name)).toEqual(["Zora"]);
    await s.aendern("g1", verifizieren);
    const neu = new Kontakte(a);
    expect((await neu.zuGruppe("g1"))?.zustand).toBe("verifiziert");
    await neu.entfernen("g2");
    expect((await new Kontakte(a).alle()).length).toBe(1);
  });

  it("teilt die Identität in Ed25519 und ML-DSA-65", () => {
    const id = new Uint8Array(1987);
    id[0] = 0x20;
    id[33] = 0x47;
    id[34] = 0xa0;
    const t = identitaetTeilen(id);
    expect(t.ed25519.length).toBe(32);
    expect(t.mldsa.length).toBe(1952);
    expect(() => identitaetTeilen(id.slice(0, 100))).toThrow();
  });
});

it("Sicherheitsnummer-QR hin und zurück", () => {
  const qr = new Uint8Array(65).fill(4);
  qr[0] = 1;
  expect(sicherheitsQrLesen(sicherheitsQrKodieren(qr))).toEqual(qr);
  expect(sicherheitsQrLesen(sicherheitsQrKodieren(qr.slice(0, 64)))).toBeUndefined();
  expect(sicherheitsQrLesen("sicherer-chat:kontakt:1:x")).toBeUndefined();
});
