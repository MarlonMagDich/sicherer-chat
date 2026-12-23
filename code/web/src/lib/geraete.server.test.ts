// Multiple devices against the local server (BA-09 T08): link flow, sync convergence through
// the Konto-Gruppe, removal = leaf removed everywhere and no reading of the next epoch.
import { afterAll, beforeAll, describe, expect, it } from "vitest";
import { ausB64, b64 } from "./bytes";
import { verifizieren } from "./kontakte";
import { serverStarten, verbinden, type Client, type Testserver } from "./testserver";

const STUNDE = 3600_000;
let s: Testserver;

beforeAll(async () => {
  s = await serverStarten();
}, 30_000);

afterAll(() => s?.beenden());

const texte = async (c: Client, gruppe: string) => (await c.nachrichten.chat(gruppe)).nachrichten.map((n) => n.text);

/** Links a new device to `a` exactly like the UI: QR on the new one, scan on `a`. */
async function koppeln(a: Client): Promise<Client> {
  const neu = await s.geraet();
  const { qr, kanal } = await neu.kopplungStarten();
  const alt = a.geraetKoppeln(qr);
  const umschlag = await neu.kopplungAbwarten(kanal);
  expect(umschlag).toBeDefined();
  await neu.kopplungAbschliessen(umschlag!, "noch eine lange Passphrase");
  const { offen } = await alt;
  expect(offen).toEqual([]);
  await neu.eingangAbholen();
  await neu.chatsAbholen();
  return neu;
}

describe("Mehrere Geräte", () => {
  let anna: Client;
  let ben: Client;
  let anna2: Client;
  let chat = "";
  let team = "";

  beforeAll(async () => {
    anna = await s.client("anna");
    ben = await s.client("ben");
    chat = await verbinden(anna, ben);
    const kontaktBen = (await anna.kontakte.zuGruppe(chat))!;
    team = (await anna.nachrichten.gruppeAnlegen("Team", [kontaktBen])).gruppe;
    await ben.eingangAbholen();
  }, 60_000);

  it("Koppeln: neues Gerät bekommt Konto, Kontakte und Gruppen, eigener Name auf dem Server gleich", async () => {
    await anna.kontakte.aendern(chat, verifizieren);
    await anna.nachrichten.abgleichen();
    anna2 = await koppeln(anna);
    expect(anna2.daten?.name).toBe("anna");
    const k = await anna2.kontakte.zuGruppe(chat);
    expect(k?.name).toBe("ben");
    expect(k?.zustand).toBe("verifiziert");
    expect((await anna2.gruppen.zuGruppe(team))?.name).toBe("Team");
    // Same account identity (safety numbers stay), own device keys.
    expect(b64(await anna2.kb.identitaet())).toBe(b64(await anna.kb.identitaet()));
    expect(b64(await anna2.kb.geraetId())).not.toBe(b64(await anna.kb.geraetId()));
    const liste = await anna.geraete();
    expect(liste).toHaveLength(2);
    expect(liste.filter((g) => g.dieses)).toHaveLength(1);
  }, 120_000);

  it("Nachrichten erreichen alle Geräte; eigene Nachrichten erscheinen als eigen", async () => {
    await ben.nachrichten.abholen(chat);
    await ben.nachrichten.senden(chat, "an alle Geräte");
    await anna.nachrichten.abholen(chat);
    await anna2.nachrichten.abholen(chat);
    expect(await texte(anna, chat)).toContain("an alle Geräte");
    expect(await texte(anna2, chat)).toContain("an alle Geräte");

    await anna2.nachrichten.senden(chat, "vom zweiten Gerät");
    await ben.nachrichten.abholen(chat);
    await anna.nachrichten.abholen(chat);
    expect(await texte(ben, chat)).toContain("vom zweiten Gerät");
    const eigen = (await anna.nachrichten.chat(chat)).nachrichten.find((n) => n.text === "vom zweiten Gerät");
    expect(eigen?.eigen).toBe(true);

    await ben.nachrichten.abholen(team);
    await ben.nachrichten.senden(team, "Gruppe");
    await anna2.nachrichten.abholen(team);
    expect(await texte(anna2, team)).toContain("Gruppe");
  }, 60_000);

  it("Abgleich: letzte Änderung gewinnt auf beiden Geräten, Kontakt löschen gilt überall", async () => {
    const kg = (await anna.nachrichten.standLesen()).kontoGruppe!.gruppe;
    await anna.einstellungenSetzen({ selbstloeschen: { nachAnsehen: 2 * STUNDE, ungesehen: 24 * STUNDE } });
    await anna.nachrichten.abgleichen();
    await new Promise((r) => setTimeout(r, 5));
    await anna2.einstellungenSetzen({ selbstloeschen: { nachAnsehen: 3 * STUNDE, ungesehen: 24 * STUNDE } });
    // The older item from device 1 arrives before device 2 ran its sync: the local change wins.
    await anna2.nachrichten.abholen(kg);
    await anna2.nachrichten.abgleichen();
    await anna.nachrichten.abholen(kg);
    await anna2.nachrichten.abholen(kg);
    expect(anna.daten?.einstellungen.selbstloeschen.nachAnsehen).toBe(3 * STUNDE);
    expect(anna2.daten?.einstellungen.selbstloeschen.nachAnsehen).toBe(3 * STUNDE);

    // Device name set on one device shows on the other.
    const ich2 = await anna2.nachrichten.geraetId();
    await anna.geraetUmbenennen(ich2, "Laptop");
    await anna2.nachrichten.abholen(kg);
    expect((await anna2.geraete()).find((g) => g.geraet === ich2)?.name).toBe("Laptop");

    // A second contact, made on device 1, reaches device 2 by Welcome + item.
    const carl = await s.client("carl");
    const chatCarl = await verbinden(anna, carl);
    await anna.nachrichten.abgleichen();
    await anna2.nachrichten.abholen(kg);
    await anna2.eingangAbholen();
    expect((await anna2.kontakte.zuGruppe(chatCarl))?.name).toBe("carl");

    await anna.kontaktLoeschen(chatCarl);
    await anna2.nachrichten.abholen(kg);
    expect(await anna2.kontakte.zuGruppe(chatCarl)).toBeUndefined();
  }, 120_000);

  // Skipped for good (FE-07): since BA-21 T06 the server only removes another device with an
  // account-signed command, which this client never sends. The web client is retired (BA-17) and
  // stays off (AU-47), so it is not ported; the native core covers removal in
  // `crates/klient/tests/kopplung.rs`, the server in `crates/server/tests/api.rs`.
  it.skip("Gerät entfernen: Blatt in allen Gruppen weg, nächste Epoche nicht lesbar, keine Zustellung", async () => {
    const eintrag = (await anna.geraete()).find((g) => !g.dieses)!;
    const offen = await anna.geraetEntfernen(eintrag);
    expect(offen).toEqual([]);
    const weg = ausB64(eintrag.geraet);
    for (const g of [chat, team]) {
      await ben.nachrichten.abholen(g);
      const m = await ben.kb.mitglieder(ausB64(g));
      expect(m.some((x) => b64(x.geraetId) === b64(weg))).toBe(false);
    }
    // The Konto-Gruppe (own devices only) no longer has its leaf either.
    const kg = (await anna.nachrichten.standLesen()).kontoGruppe!.gruppe;
    const eigene = await anna.kb.mitglieder(ausB64(kg));
    expect(eigene.map((x) => b64(x.geraetId))).toEqual([await anna.nachrichten.geraetId()]);
    await ben.nachrichten.senden(chat, "nach dem Entfernen");
    // The removed device has no session any more: no delivery.
    await expect(anna2.api.geraeteListe()).rejects.toThrow();
    // Even with the group state it keeps, the new epoch is unreadable.
    const c = await anna2.nachrichten.chat(chat);
    expect(c.nachrichten.some((n) => n.text === "nach dem Entfernen")).toBe(false);
    const geheim = ben.kb.senden(ausB64(chat), new TextEncoder().encode("geheim"));
    expect(() => anna2.kb.empfangen(ausB64(chat), geheim, false)).toThrow();
    await anna.nachrichten.abholen(chat);
    expect(await texte(anna, chat)).toContain("nach dem Entfernen");
  }, 120_000);
});
