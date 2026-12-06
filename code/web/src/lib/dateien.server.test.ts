// Images and files between simulated clients against the local server (BA-08 T05–T09).
import { afterAll, beforeAll, describe, expect, it } from "vitest";
import { serverStarten, verbinden, type Client, type Testserver } from "./testserver";
import { DateiFehler, MAX_DATEI } from "./dateien";
import { DATEI, DATEI_ALT } from "./inhalt";
import { b64, zufall } from "./bytes";

let s: Testserver;

beforeAll(async () => {
  s = await serverStarten();
}, 30_000);

afterAll(() => s?.beenden());

const muster = (n: number) => {
  const d = new Uint8Array(n);
  for (let i = 0; i < n; i++) d[i] = (i * 7 + 3) & 0xff;
  return d;
};

describe("Dateien über den Server", () => {
  let uhr = Date.now();
  let anna: Client;
  let ben: Client;
  let gruppe = "";

  beforeAll(async () => {
    anna = await s.client("anna", () => uhr);
    ben = await s.client("ben", () => uhr);
    gruppe = await verbinden(anna, ben);
  }, 30_000);

  async function blobDa(ref: string): Promise<boolean> {
    const r = await fetch(`${s.basis}/api/dateien/${ref}?leser=${b64(zufall(16))}`, {
      headers: { authorization: `Bearer ${(anna.api as unknown as { sitzung: string }).sitzung}` },
    });
    await r.arrayBuffer();
    return r.ok;
  }

  it("Bild: verschlüsselt hochgeladen, Schlüssel in der Nachricht, nach Quittung vom Server weg", async () => {
    const inhalt = muster(300_000);
    const n = await anna.nachrichten.dateiSenden(gruppe, { name: "foto.png", typ: "image/png", inhalt });
    expect(n.datei?.groesse).toBe(300_000);
    // The server holds only padded ciphertext.
    const r = await fetch(`${s.basis}/api/dateien/${n.datei!.ref}?leser=${b64(zufall(16))}`, {
      headers: { authorization: `Bearer ${(anna.api as unknown as { sitzung: string }).sitzung}` },
    });
    const blob = new Uint8Array(await r.arrayBuffer());
    expect(blob.length % (256 * 1024 + 16)).toBe(0);
    expect(Buffer.from(blob).includes(Buffer.from(inhalt.subarray(0, 64)))).toBe(false);

    await ben.nachrichten.abholen(gruppe);
    const m = (await ben.nachrichten.chat(gruppe)).nachrichten.at(-1)!;
    expect([m.datei?.name, m.datei?.typ, m.eigen]).toEqual(["foto.png", "image/png", false]);
    expect(await ben.nachrichten.dateiLaden(gruppe, m.id)).toEqual(inhalt);
    // erwartet = Ben's one device: gone after his ack.
    expect(await blobDa(n.datei!.ref)).toBe(false);
    // Local copy stays readable (encrypted at rest), also for the sender.
    expect(await ben.tresor.lesen(DATEI(gruppe, m.id))).toEqual(inhalt);
    expect(await anna.nachrichten.dateiLaden(gruppe, n.id)).toEqual(inhalt);
  });

  it("25 MB Rundreise über den Server", async () => {
    const inhalt = muster(MAX_DATEI);
    const n = await anna.nachrichten.dateiSenden(gruppe, { name: "gross.bin", typ: "application/octet-stream", inhalt });
    await ben.nachrichten.abholen(gruppe);
    const m = (await ben.nachrichten.chat(gruppe)).nachrichten.find((x) => x.id === n.id)!;
    const zurueck = await ben.nachrichten.dateiLaden(gruppe, m.id);
    expect(zurueck.length).toBe(MAX_DATEI);
    expect(Buffer.compare(zurueck, inhalt)).toBe(0); // toEqual walks 26 M elements (minutes)
  }, 120_000);

  it("über 25 MB: abgelehnt, nichts hochgeladen, keine Nachricht", async () => {
    const vorher = (await anna.nachrichten.chat(gruppe)).nachrichten.length;
    await expect(
      anna.nachrichten.dateiSenden(gruppe, { name: "zu-gross.bin", typ: "", inhalt: new Uint8Array(MAX_DATEI + 1) }),
    ).rejects.toBeInstanceOf(DateiFehler);
    expect((await anna.nachrichten.chat(gruppe)).nachrichten.length).toBe(vorher);
  });

  it("Selbstlöschung entfernt auch die lokale Kopie der Datei", async () => {
    const n = await anna.nachrichten.dateiSenden(gruppe, { name: "notiz.txt", typ: "text/plain", inhalt: muster(500) });
    await ben.nachrichten.abholen(gruppe);
    await ben.nachrichten.dateiLaden(gruppe, n.id);
    await ben.nachrichten.ansehen(gruppe);
    expect(await ben.tresor.lesen(DATEI(gruppe, n.id))).toBeDefined();
    uhr += 2 * 24 * 3600_000; // viewed + 1 day (default rule) has passed
    expect(await ben.nachrichten.fegen()).toBeGreaterThan(0);
    expect((await ben.nachrichten.chat(gruppe)).nachrichten.some((x) => x.id === n.id)).toBe(false);
    expect(await ben.tresor.lesen(DATEI(gruppe, n.id))).toBeUndefined();
    expect(await anna.nachrichten.fegen()).toBeGreaterThan(0);
    expect(await anna.tresor.lesen(DATEI(gruppe, n.id))).toBeUndefined();
  });

  it("PC-02: lokale Kopie an Chat und Nachricht gebunden, fremder Chat mit gleicher id ersetzt nichts", async () => {
    const inhalt = muster(1000);
    const n = await anna.nachrichten.dateiSenden(gruppe, { name: "a.txt", typ: "text/plain", inhalt });
    await ben.nachrichten.abholen(gruppe);
    // A member of another chat reuses the id: its file lands under the other chat's key.
    await ben.tresor.schreiben(DATEI("andere-gruppe", n.id), muster(10));
    expect(await ben.nachrichten.dateiLaden(gruppe, n.id)).toEqual(inhalt);
    expect(await ben.tresor.lesen(DATEI("andere-gruppe", n.id))).toEqual(muster(10));
  });

  it("PC-02: Kopie unter dem alten Schlüssel wird einmal übernommen", async () => {
    const n = await anna.nachrichten.dateiSenden(gruppe, { name: "b.txt", typ: "text/plain", inhalt: muster(700) });
    await anna.tresor.entfernen(DATEI(gruppe, n.id));
    await anna.tresor.schreiben(DATEI_ALT(n.id), muster(700));
    expect(await anna.nachrichten.dateiLaden(gruppe, n.id)).toEqual(muster(700));
    expect(await anna.tresor.lesen(DATEI_ALT(n.id))).toBeUndefined();
    expect(await anna.tresor.lesen(DATEI(gruppe, n.id))).toEqual(muster(700));
  });
});
