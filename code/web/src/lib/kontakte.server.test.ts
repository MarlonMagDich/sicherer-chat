// Two (and more) simulated clients against the local server binary (BA-06 T02/T09): real wasm
// core per client, real HTTP + WebSocket, fake IndexedDB. Needs `target/debug/server`
// (built by `cargo test` / `cargo build -p server`).
import { meldungBauen } from "./melden";
import { spawn, type ChildProcess } from "node:child_process";
import { existsSync, mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { IDBFactory } from "fake-indexeddb";
import { afterAll, beforeAll, describe, expect, it, vi } from "vitest";
import { befehleErstellen, type Befehl, type Befehle } from "../kern/befehle";
import { initSync } from "../kern/pkg/kern.js";
import { webPlattform } from "../plattform";
import { Api } from "./api";
import { ausB64, b64 } from "./bytes";
import { fingerabdruck, QR_GUELTIG_MS } from "./beziehung";
import { Konto, type KernZugriff } from "./konto";
import { Tresor } from "./speicher";

const BINAER = new URL("../../../target/debug/server", import.meta.url).pathname;
const KLEIN = { speicherKib: 19 * 1024, durchlaeufe: 2 };

let prozess: ChildProcess | undefined;
let verzeichnis = "";
let basis = "";

function kernFuer(): KernZugriff & { b: Befehle } {
  const b = befehleErstellen();
  return {
    b,
    rufen: (<B extends Befehl>(n: B, ...args: Parameters<Befehle[B]>) =>
      Promise.resolve().then(() => (b[n] as (...a: unknown[]) => unknown)(...args))) as KernZugriff["rufen"],
    beenden: () => b.schliessen(),
  };
}

const offen: Konto[] = [];
/** Clients by name: the server allows 10 registrations per hour and IP, so tests reuse them. */
const clients = new Map<string, Konto & { kb: Befehle }>();

async function client(name: string): Promise<Konto & { kb: Befehle }> {
  const p = webPlattform(new IDBFactory());
  const k = kernFuer();
  const tresor = new Tresor(p, (a, s, m, t) => Promise.resolve(k.b.argon2id(a, s, m, t)), KLEIN);
  const konto = new Konto(p, tresor, new Api({ basis, WebSocket }), k);
  await konto.registrieren(name, "", "eine lange Passphrase");
  offen.push(konto);
  const c = Object.assign(konto, { kb: k.b });
  clients.set(name, c);
  return c;
}

beforeAll(async () => {
  if (!existsSync(BINAER)) throw new Error(`Server-Binary fehlt: ${BINAER} (cargo build -p server)`);
  initSync({ module: readFileSync(new URL("../kern/pkg/kern_bg.wasm", import.meta.url)) });
  verzeichnis = mkdtempSync(join(tmpdir(), "chat-ba06-"));
  const port = 20000 + Math.floor(Math.random() * 20000);
  basis = `http://127.0.0.1:${port}`;
  prozess = spawn(BINAER, [], {
    env: {
      ...process.env,
      CHAT_ADRESSE: `127.0.0.1:${port}`,
      CHAT_DATEN: verzeichnis,
      CHAT_WEB: verzeichnis,
      CHAT_REGISTRIERUNG: "offen",
      CHAT_ATTESTIERUNG: "aus",
    },
    stdio: "ignore",
  });
  for (let i = 0; i < 300; i++) {
    const ok = await fetch(`${basis}/api/gesundheit`).then(
      (r) => r.ok,
      () => false,
    );
    if (ok) return;
    await new Promise((r) => setTimeout(r, 100));
  }
  throw new Error("Server startet nicht");
}, 30_000);

afterAll(() => {
  for (const k of offen) k.sperren();
  prozess?.kill();
  rmSync(verzeichnis, { recursive: true, force: true });
});

/** Both sides share the group: a message from `a` decrypts at `b`. */
async function gemeinsameGruppe(a: Konto & { kb: Befehle }, b: Konto & { kb: Befehle }, gruppe: string) {
  const g = ausB64(gruppe);
  const n = a.kb.senden(g, new TextEncoder().encode("hallo"));
  const e = b.kb.empfangen(g, n, false);
  expect(e.art).toBe("nachricht");
  if (e.art === "nachricht") expect(new TextDecoder().decode(e.daten)).toBe("hallo");
}

describe("Kontakte gegen den lokalen Server", () => {
  it("Benutzername: Anfrage, Annehmen, gemeinsame Gruppe und Postfach", async () => {
    const alice = await client("alice");
    const bert = await client("bert");
    const k = await alice.beziehungen.aufbauen("bert", "name");
    expect(k.zustand).toBe("unverifiziert");
    await bert.eingangAbholen();
    expect(await bert.kontakte.alle()).toEqual([]);
    const anfragen = await bert.beziehungen.anfragen();
    expect(anfragen.map((a) => a.name)).toEqual(["alice"]);
    const kb = await bert.beziehungen.annehmen(anfragen[0]!.gruppe);
    expect(kb.name).toBe("alice");
    expect(kb.gruppe).toBe(k.gruppe);
    expect(kb.postfach.id).toBe(k.postfach.id);
    expect(kb.identitaet).not.toBe(k.identitaet);
    expect(await bert.beziehungen.anfragen()).toEqual([]);
    await gemeinsameGruppe(alice, bert, k.gruppe);
    // The group mailbox exists and accepts the shared token.
    const r = await bert.relais();
    const a = await r.anfrage("abholen", { ziel: "gruppe", postfach: kb.postfach.id, token: kb.postfach.token });
    expect(a.epoche).toBe(kb.postfach.epoche);
    // Contacts persist across lock/unlock.
    bert.sperren();
    expect(await bert.entsperren("eine lange Passphrase")).toBe(true);
    expect((await bert.kontakte.alle()).map((x) => x.name)).toEqual(["alice"]);
  }, 60_000);

  it("Benutzername: Ablehnen verwirft still, unbekannter Name scheitert", async () => {
    const clara = await client("clara");
    const dora = await client("dora");
    await clara.beziehungen.aufbauen("dora", "name");
    await dora.eingangAbholen();
    const [a] = await dora.beziehungen.anfragen();
    const vorher = dora.kb.gruppen().length;
    await dora.beziehungen.ablehnen(a!.gruppe);
    expect(dora.kb.gruppen().length).toBe(vorher - 1);
    expect(await dora.beziehungen.anfragen()).toEqual([]);
    expect(await dora.kontakte.alle()).toEqual([]);
    await expect(clara.beziehungen.aufbauen("niemand", "name")).rejects.toThrow("Diesen Benutzernamen gibt es nicht.");
    await expect(clara.beziehungen.aufbauen("clara", "name")).rejects.toThrow("Das bist du selbst.");
    await expect(clara.beziehungen.aufbauen("dora", "name")).rejects.toThrow("schon ein Kontakt");
  }, 60_000);

  it("Einladungscode: Einlösen fügt beide Seiten automatisch hinzu, nur einmal", async () => {
    const emil = await client("emil");
    const frida = await client("frida");
    const gustav = await client("gustav");
    const code = await emil.beziehungen.codeErstellen();
    const k = await frida.beziehungen.codeEinloesen(code.toUpperCase());
    expect(k.name).toBe("emil");
    expect(k.weg).toBe("code");
    await emil.eingangAbholen();
    expect(await emil.beziehungen.anfragen()).toEqual([]);
    const [ke] = await emil.kontakte.alle();
    expect(ke?.name).toBe("frida");
    expect(ke?.zustand).toBe("unverifiziert");
    await gemeinsameGruppe(frida, emil, k.gruppe);
    await expect(gustav.beziehungen.codeEinloesen(code)).rejects.toThrow("ungültig oder abgelaufen");
  }, 60_000);

  it("QR persönlich: beide Seiten verifiziert, falscher Fingerabdruck bricht ab", async () => {
    const hanna = await client("hanna");
    const ida = await client("ida");
    const geheimnis = await hanna.beziehungen.qrGeheimnis();
    const fp = await fingerabdruck(hanna.kb.identitaet());
    await expect(
      ida.beziehungen.aufbauen("hanna", "qr", { geheimnis, fingerabdruck: new Uint8Array(16) }),
    ).rejects.toThrow("passt nicht");
    expect(ida.kb.gruppen()).toEqual([]);
    const k = await ida.beziehungen.aufbauen("hanna", "qr", { geheimnis, fingerabdruck: fp });
    expect(k.zustand).toBe("verifiziert");
    await hanna.eingangAbholen();
    const [kh] = await hanna.kontakte.alle();
    expect(kh?.name).toBe("ida");
    expect(kh?.zustand).toBe("verifiziert");
    await gemeinsameGruppe(hanna, ida, k.gruppe);
    // Same safety number on both sides.
    expect(hanna.kb.sicherheitsnummer(ida.kb.identitaet()).qr).toEqual(
      ida.kb.sicherheitsnummer(hanna.kb.identitaet()).qr,
    );
  }, 60_000);

  it("PC-03: QR aus Foto oder Screenshot fügt beide Seiten unverifiziert hinzu", async () => {
    // Reused clients (registration limit): clara shows the QR, ida photographs it.
    const [clara, ida] = ["clara", "ida"].map((n) => clients.get(n)!);
    const geheimnis = await clara.beziehungen.qrGeheimnis();
    const fp = await fingerabdruck(clara.kb.identitaet());
    const k = await ida.beziehungen.aufbauen("clara", "qr", { geheimnis, fingerabdruck: fp, ausFoto: true });
    expect(k.zustand).toBe("unverifiziert");
    await clara.eingangAbholen();
    const kc = await clara.kontakte.zuName("ida");
    expect([kc?.weg, kc?.zustand]).toEqual(["qr", "unverifiziert"]);
    expect(await clara.beziehungen.anfragen()).toEqual([]);
  }, 60_000);

  it("Abgelaufener eigener Code oder QR-Schlüssel: keine automatische Aufnahme, sondern Anfrage", async () => {
    const [frida, gustav, hanna, dora] = ["frida", "gustav", "hanna", "dora"].map((n) => clients.get(n)!);
    const code = await gustav.beziehungen.codeErstellen();
    await frida.beziehungen.codeEinloesen(code);
    const jetzt = Date.now();
    const uhr = vi.spyOn(Date, "now").mockReturnValue(jetzt + 24 * 3600_000 + 1000);
    try {
      await gustav.eingangAbholen();
    } finally {
      uhr.mockRestore();
    }
    expect(await gustav.kontakte.zuName("frida")).toBeUndefined();
    expect((await gustav.beziehungen.anfragen()).map((a) => a.name)).toEqual(["frida"]);

    const geheimnis = await hanna.beziehungen.qrGeheimnis();
    const fp = await fingerabdruck(hanna.kb.identitaet());
    // hanna is connected and subscribed, so the push may process the envelope at once: the
    // clock has to be past the secret's validity before dora sends.
    const uhr2 = vi.spyOn(Date, "now").mockReturnValue(Date.now() + QR_GUELTIG_MS + 1000);
    try {
      await dora.beziehungen.aufbauen("hanna", "qr", { geheimnis, fingerabdruck: fp });
      await hanna.eingangAbholen();
    } finally {
      uhr2.mockRestore();
    }
    expect(await hanna.kontakte.zuName("dora")).toBeUndefined();
    expect((await hanna.beziehungen.anfragen()).map((a) => a.name)).toEqual(["dora"]);
  }, 60_000);

  it("Kontakt löschen entfernt Gruppenpostfach, Gruppe und Eintrag", async () => {
    const [alice, bert] = ["alice", "bert"].map((n) => clients.get(n)!);
    const k = (await alice.kontakte.zuName("bert"))!;
    const kb = (await bert.kontakte.zuName("alice"))!;
    await alice.kontaktLoeschen(k.gruppe);
    expect(await alice.kontakte.alle()).toEqual([]);
    expect(alice.kb.gruppen().map(b64)).not.toContain(k.gruppe);
    const r = await bert.relais();
    await expect(
      r.anfrage("abholen", { ziel: "gruppe", postfach: kb.postfach.id, token: kb.postfach.token }),
    ).rejects.toThrow("Nicht gefunden.");
    // Deleting again (or from the other side) is fine.
    await bert.kontaktLoeschen(kb.gruppe);
    expect(await bert.kontakte.alle()).toEqual([]);
  }, 60_000);

  it("BA-14: Blockieren löscht den Kontakt, spätere Anfragen werden still verworfen; Melden erreicht den Server", async () => {
    const [clara, dora] = ["clara", "dora"].map((n) => clients.get(n)!);
    // From the rejected request above, clara still has dora as a contact.
    const alt = await clara.kontakte.zuName("dora");
    if (alt) await clara.kontaktLoeschen(alt.gruppe);
    await clara.beziehungen.aufbauen("dora", "name");
    await dora.eingangAbholen();
    const a = (await dora.beziehungen.anfragen()).find((x) => x.name === "clara");
    const kd = await dora.beziehungen.annehmen(a!.gruppe);
    // Report first (sealed to the operator key, the server only takes ciphertext), then block.
    const m = meldungBauen({
      melder: dora.name,
      chat: "kontakt",
      kontakt: { name: kd.name, identitaet: kd.identitaet },
      grund: "spam",
      kommentar: "",
      nachrichten: [{ id: "x", eigen: false, text: "Kauf jetzt!", zeit: 1, empfangen: 1 }],
    });
    await dora.melden(m);
    await dora.kontaktBlockieren(kd.gruppe);
    expect((await dora.kontakte.alle()).map((x) => x.name)).not.toContain("clara");
    expect((await dora.blockierte()).map((b) => b.name)).toEqual(["clara"]);
    await clara.kontaktLoeschen((await clara.kontakte.zuName("dora"))!.gruppe);
    await clara.beziehungen.aufbauen("dora", "name");
    const vorher = dora.kb.gruppen().length;
    await dora.eingangAbholen();
    expect((await dora.beziehungen.anfragen()).map((x) => x.name)).not.toContain("clara");
    expect(dora.kb.gruppen().length).toBe(vorher);
    // Unblocked: the next request shows up again.
    await dora.blockierungAufheben(kd.identitaet);
    await clara.kontaktLoeschen((await clara.kontakte.zuName("dora"))!.gruppe);
    await clara.beziehungen.aufbauen("dora", "name");
    await dora.eingangAbholen();
    expect((await dora.beziehungen.anfragen()).map((x) => x.name)).toContain("clara");
  }, 60_000);

  it("Schlüsselwechsel: fremdes Konto in der Kontaktgruppe pausiert den Chat", async () => {
    // emil and frida are contacts (invite code test); gustav is a third account.
    const [emil, frida, gustav] = ["emil", "frida", "gustav"].map((n) => clients.get(n)!);
    const k = (await frida.kontakte.zuName("emil"))!;
    const g = ausB64(k.gruppe);
    // frida's device adds a leaf of another account (as a malicious or broken client could).
    const a = frida.kb.hinzufuegen(g, [gustav.kb.schluesselpakete(1)[0]!]);
    frida.kb.bestaetigt(g);
    expect(emil.kb.empfangen(g, a.commit, true).art).toBe("commit");
    const [ke] = await emil.schluesselPruefen();
    expect(ke?.zustand).toBe("schluessel_geaendert");
    expect(ke?.neueIdentitaet).toBe(b64(gustav.kb.identitaet()));
  }, 60_000);

  it("PA2-02: Anfrage, deren Name im Verzeichnis einem anderen Konto gehört, wird verworfen", async () => {
    // A patched client can put any name into its credential (the registration signature only
    // covers what its own core signs). Simulated from the receiver's side: the directory entry
    // of the claimed name „alice“ belongs to another account (bert's certificates).
    const ida = clients.get("ida")!;
    const echt = ida.api.verzeichnis.bind(ida.api);
    const fremd = await echt("bert");
    const spion = vi.spyOn(ida.api, "verzeichnis").mockImplementation((n) => (n === "alice" ? Promise.resolve(fremd) : echt(n)));
    const vorher = ida.kb.gruppen().length;
    await clients.get("alice")!.beziehungen.aufbauen("ida", "name");
    await ida.eingangAbholen();
    expect((await ida.beziehungen.anfragen()).map((a) => a.name)).not.toContain("alice");
    expect(ida.kb.gruppen().length).toBe(vorher);
    spion.mockRestore();
    // With the matching directory entry a request arrives.
    await clients.get("emil")!.beziehungen.aufbauen("ida", "name");
    await ida.eingangAbholen();
    expect((await ida.beziehungen.anfragen()).map((a) => a.name)).toContain("emil");
  }, 60_000);
});
