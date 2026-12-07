import { describe, expect, it } from "vitest";
import { kontaktWert, zustandUebernehmen } from "./abgleich";
import type { Kontakt } from "./kontakte";

const kontakt = (teil: Partial<Kontakt> = {}): Kontakt => ({
  name: "bert",
  identitaet: "ID-A",
  zustand: "unverifiziert",
  gruppe: "g",
  postfach: { id: "p", token: "t", epoche: 0 },
  geraete: [],
  weg: "name",
  angelegt: 1,
  ...teil,
});

describe("Abgleich des Verifizierungszustands", () => {
  it("übernimmt den Zustand für dieselbe Identität", () => {
    const w = kontaktWert(kontakt({ zustand: "verifiziert" }));
    expect(zustandUebernehmen(kontakt(), w).zustand).toBe("verifiziert");
  });

  it("PC-12: ignoriert einen Zustand für eine andere Identität", () => {
    const k = kontakt();
    const w = kontaktWert(kontakt({ identitaet: "ID-B", zustand: "verifiziert", weg: "qr" }));
    expect(zustandUebernehmen(k, w)).toBe(k);
  });
});
