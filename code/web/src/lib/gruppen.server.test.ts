// Real MLS groups between simulated clients against the local server (BA-08).
import { afterAll, beforeAll, describe, expect, it } from "vitest";
import { serverStarten, verbinden, type Client, type Testserver } from "./testserver";
import type { Kontakt } from "./kontakte";
import { GruppenFehler } from "./gruppen";

let s: Testserver;

beforeAll(async () => {
  s = await serverStarten();
}, 30_000);

afterAll(() => s?.beenden());

async function kontakt(c: Client, name: string): Promise<Kontakt> {
  const k = await c.kontakte.zuName(name);
  if (!k) throw new Error(`kein Kontakt ${name}`);
  return k;
}

const namen = async (c: Client, g: string) =>
  ((await c.gruppen.zuGruppe(g))?.mitglieder ?? []).map((m) => m.name).sort();

describe("Gruppen über den Server", () => {
  let anna: Client;
  let ben: Client;
  let carl: Client;
  let dora: Client;
  let g = "";

  beforeAll(async () => {
    [anna, ben, carl, dora] = await Promise.all(["anna", "ben", "carl", "dora"].map((n) => s.client(n)));
    for (const x of [ben, carl, dora]) await verbinden(anna, x);
  }, 60_000);

  it("Anlegen: Welcome pro Gerät, Name und Admin in der Gruppe", async () => {
    const e = await anna.nachrichten.gruppeAnlegen("  Wandern  ", [await kontakt(anna, "ben"), await kontakt(anna, "carl")]);
    g = e.gruppe;
    expect(e.name).toBe("Wandern");
    expect(e.admin).toBe(true);
    await ben.eingangAbholen();
    await carl.eingangAbholen();
    for (const x of [ben, carl]) {
      const eb = await x.gruppen.zuGruppe(g);
      expect(eb?.name).toBe("Wandern");
      expect(eb?.admin).toBe(false);
      expect(eb?.postfach.id).toBe(e.postfach.id);
      expect(eb?.mitglieder.find((m) => m.admin)?.name).toBe("anna");
    }
    expect(await namen(ben, g)).toEqual(["anna", "ben", "carl"]);
  });

  it("Nur Admins ändern die Gruppe; Umbenennen erreicht alle", async () => {
    await expect(ben.nachrichten.umbenennen(g, "Ben-Gruppe")).rejects.toBeInstanceOf(GruppenFehler);
    await anna.nachrichten.umbenennen(g, "Wandern Süd");
    await ben.nachrichten.abholen(g);
    await carl.nachrichten.abholen(g);
    expect((await ben.gruppen.zuGruppe(g))?.name).toBe("Wandern Süd");
    expect((await carl.gruppen.zuGruppe(g))?.name).toBe("Wandern Süd");
  });

  it("Hinzufügen per Commit, Admin-Rolle vergeben", async () => {
    await anna.nachrichten.mitgliederHinzufuegen(g, [await kontakt(anna, "dora")]);
    await dora.eingangAbholen();
    expect((await dora.gruppen.zuGruppe(g))?.name).toBe("Wandern Süd");
    for (const x of [ben, carl]) await x.nachrichten.abholen(g);
    expect(await namen(carl, g)).toEqual(["anna", "ben", "carl", "dora"]);
    const benId = (await kontakt(anna, "ben")).identitaet;
    await anna.nachrichten.adminSetzen(g, benId, true);
    await ben.nachrichten.abholen(g);
    expect((await ben.gruppen.zuGruppe(g))?.admin).toBe(true);
  });

  it("Entfernen: Mitglied scheidet aus, die anderen sehen es", async () => {
    const carlId = (await kontakt(anna, "carl")).identitaet;
    await ben.nachrichten.abholen(g);
    await ben.nachrichten.mitgliedEntfernen(g, carlId);
    await carl.nachrichten.abholen(g);
    expect((await carl.nachrichten.chat(g)).beendet).toBe(true);
    await anna.nachrichten.abholen(g);
    expect(await namen(anna, g)).toEqual(["anna", "ben", "dora"]);
  });

  it("Verlassen: Vorschlag, ein anderes Mitglied schreibt ihn fest", async () => {
    await dora.nachrichten.abholen(g);
    await dora.nachrichten.verlassen(g);
    expect((await dora.gruppen.zuGruppe(g))?.verlassen).toBeDefined();
    await ben.nachrichten.abholen(g); // commits Dora's proposal
    await dora.nachrichten.abholen(g);
    expect((await dora.nachrichten.chat(g)).beendet).toBe(true);
    await anna.nachrichten.abholen(g);
    expect(await namen(anna, g)).toEqual(["anna", "ben"]);
  });

  it("Letzter Admin muss erst einen anderen Admin ernennen", async () => {
    const benId = (await kontakt(anna, "ben")).identitaet;
    await anna.nachrichten.adminSetzen(g, benId, false);
    await expect(anna.nachrichten.verlassen(g)).rejects.toThrow("Ernenne zuerst");
  });
});
