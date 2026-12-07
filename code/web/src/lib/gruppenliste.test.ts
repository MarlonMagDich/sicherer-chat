// Group senders and members are resolved by account identity, never by name (BA-13 PA-01/PC-01).
import { describe, expect, it } from "vitest";
import { absenderAnzeige, ANDERES_KONTO, gruppennameSauber, MAX_GRUPPENNAME, mitgliedArt } from "./gruppenliste";
import type { Kontakt } from "./kontakte";

const alice: Kontakt = {
  name: "alice",
  identitaet: "ID-ALICE",
  zustand: "verifiziert",
  gruppe: "G",
  postfach: { id: "P", token: "T", epoche: 1 },
  geraete: [],
  weg: "qr",
  angelegt: 0,
};

describe("Absender und Mitglieder nach Kontoidentität", () => {
  it("Kontakt: gleiche Identität → Name des Kontakts, keine Marke", () => {
    expect(absenderAnzeige({ absender: "alice", absenderIdentitaet: "ID-ALICE" }, [alice])).toEqual({
      name: "alice",
      marke: "",
    });
    expect(mitgliedArt({ name: "alice", identitaet: "ID-ALICE", eigen: false }, [alice]).kontakt).toBe(alice);
  });

  it("gleicher Name, anderes Konto: Gruppenmitglied mit Warnung, nie der Kontakt", () => {
    const a = absenderAnzeige({ absender: "alice", absenderIdentitaet: "ID-MALLORY" }, [alice]);
    expect(a).toEqual({ name: "alice", marke: "Gruppenmitglied", warnung: ANDERES_KONTO });
    const m = mitgliedArt({ name: "alice", identitaet: "ID-MALLORY", eigen: false }, [alice]);
    expect([m.kontakt, m.marke, m.warnung]).toEqual([undefined, "Gruppenmitglied", ANDERES_KONTO]);
  });

  it("anderer Name, Identität eines Kontakts: der Kontakt (Name aus dem Kontakt)", () => {
    expect(absenderAnzeige({ absender: "alicia", absenderIdentitaet: "ID-ALICE" }, [alice]).name).toBe("alice");
  });

  it("Fremder ohne Namensgleichheit; alte Nachricht ohne Identität bleibt unbestätigt", () => {
    expect(absenderAnzeige({ absender: "dora", absenderIdentitaet: "ID-DORA" }, [alice])).toEqual({
      name: "dora",
      marke: "Gruppenmitglied",
    });
    expect(absenderAnzeige({ absender: "alice" }, [alice])).toEqual({ name: "alice", marke: "Gruppenmitglied" });
  });
});

describe("Empfangene Gruppennamen (PC2-03)", () => {
  it("ohne Format- und Steuerzeichen, gekürzt, Emoji-Folgen bleiben", () => {
    expect(gruppennameSauber("Familie‮gpj.exe")).toBe("Familiegpj.exe");
    expect(gruppennameSauber("a​b\u0007c\n d")).toBe("abc d");
    expect(gruppennameSauber("👨‍👩‍👧 Familie")).toBe("👨‍👩‍👧 Familie");
    expect([...gruppennameSauber("x".repeat(300))!].length).toBe(MAX_GRUPPENNAME);
    expect(gruppennameSauber("‮​ ")).toBeUndefined();
    expect(gruppennameSauber(undefined)).toBeUndefined();
  });
});
