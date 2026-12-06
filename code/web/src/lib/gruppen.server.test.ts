// Real MLS groups between simulated clients against the local server (BA-08).
import { afterAll, beforeAll, describe, expect, it } from "vitest";
import { serverStarten, verbinden, type Client, type Testserver } from "./testserver";
import type { Kontakt } from "./kontakte";
import { GruppenFehler, mitgliedArt } from "./gruppen";
import { b64, zufall } from "./bytes";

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

  it("Zustellung: ein Einwurf für alle Geräte, Absender sichtbar, Nicht-Kontakt = Gruppenmitglied", async () => {
    await anna.nachrichten.abholen(g);
    await anna.nachrichten.senden(g, "Hallo Gruppe");
    for (const x of [ben, carl, dora]) {
      await x.nachrichten.abholen(g);
      const n = (await x.nachrichten.chat(g)).nachrichten.at(-1);
      expect([n?.text, n?.absender, n?.eigen]).toEqual(["Hallo Gruppe", "anna", false]);
      expect(n?.absenderIdentitaet).toBe(b64(anna.kb.identitaet()));
    }
    await dora.nachrichten.senden(g, "Hallo von Dora");
    await ben.nachrichten.abholen(g);
    const eb = await ben.gruppen.zuGruppe(g);
    const doraM = eb?.mitglieder.find((m) => m.name === "dora");
    if (!doraM) throw new Error("dora fehlt");
    expect(mitgliedArt(doraM, await ben.kontakte.alle()).marke).toBe("Gruppenmitglied");
    const annaM = eb?.mitglieder.find((m) => m.name === "anna");
    if (!annaM) throw new Error("anna fehlt");
    expect(mitgliedArt(annaM, await ben.kontakte.alle()).kontakt?.name).toBe("anna");
    // Delivered once every device of every member acknowledged.
    for (const x of [anna, carl, dora, anna]) await x.nachrichten.abholen(g);
    const eigene = (await anna.nachrichten.chat(g)).nachrichten.filter((n) => n.eigen);
    expect(eigene.at(-1)?.zustand).toBe("zugestellt");
  });

  it("Entfernen: Mitglied scheidet aus, bekommt nichts Neues mehr", async () => {
    const carlId = (await kontakt(anna, "carl")).identitaet;
    await ben.nachrichten.abholen(g);
    await ben.nachrichten.mitgliedEntfernen(g, carlId);
    await carl.nachrichten.abholen(g);
    expect((await carl.nachrichten.chat(g)).beendet).toBe(true);
    await anna.nachrichten.abholen(g);
    expect(await namen(anna, g)).toEqual(["anna", "ben", "dora"]);
    await anna.nachrichten.senden(g, "ohne Carl");
    // Carl's last token only reaches the epochs he was a member of.
    const ec = await carl.gruppen.zuGruppe(g);
    if (!ec) throw new Error("Eintrag fehlt");
    const r = (await (await carl.relais()).anfrage("abholen", {
      ziel: "gruppe",
      postfach: ec.postfach.id,
      token: ec.postfach.token,
      leser: b64(zufall(16)),
    })) as { eintraege: { epoche: number }[]; mehr: boolean };
    expect(r.eintraege.every((e) => e.epoche <= ec.postfach.epoche)).toBe(true);
    expect(r.mehr).toBe(true);
    await expect(
      (await carl.relais()).anfrage("einwerfen", {
        ziel: "gruppe",
        postfach: ec.postfach.id,
        token: ec.postfach.token,
        epoche: ec.postfach.epoche + 1,
        commit: false,
        erwartet: 3,
        daten: b64(zufall(64)),
      }),
    ).rejects.toThrow();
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
