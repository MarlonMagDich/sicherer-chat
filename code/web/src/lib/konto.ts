// Account of this device: crypto session in the worker, encrypted store, server API.
//
// Records in the store: `kern` (state export of the crypto core) and `konto` (Kontodaten).
// Locking terminates the crypto worker (all wasm memory gone), drops the data key, the server
// session and the device signer; nothing decrypted stays reachable.
import * as kern from "../kern";
import type { Plattform } from "../plattform";
import { Api, ApiFehler, type Einladung, type OffeneEinladung, type Verbindung } from "./api";
import { Beziehungen, type Relais } from "./beziehung";
import { b64, ausB64, sha256, wischen, zufall } from "./bytes";
import { auffuellen } from "./schluessel";
import { bestaetigen, Kontakte, type Kontakt } from "./kontakte";
import { STANDARD_QUITTUNGEN } from "./empfangen";
import { Nachrichten } from "./nachrichten";
import { Gruppen } from "./gruppenliste";
import type { Quittungswahl } from "./quittungen";
import { STANDARD_REGEL, type Regel } from "./selbstloeschen";
import { schluesselPruefen } from "./schluesselwechsel";
import { Tresor } from "./speicher";
import { blockierteLesen, blockierungAufheben, blockierungSetzen, type Blockiert, type Meldung } from "./melden";
import { MELDESTELLE_SCHLUESSEL } from "../meldestelle-schluessel";
import { geraetenameLesen, standardGeraetename, type Kopplungsdaten } from "./abgleich";
import {
  ABFRAGE_MS,
  abfragen,
  KOPPLUNG_MS,
  kopplungQrKodieren,
  kopplungQrLesen,
  KopplungsFehler,
  warten,
} from "./geraete";

/** A device of this account as shown under „Geräte“. */
export interface Geraeteeintrag {
  /** Server device id. */
  id: number;
  /** MLS device id (base64url). */
  geraet: string;
  /** Synced name; empty if none was set. */
  name: string;
  /** Day added (days since the Unix epoch). */
  tag: number;
  dieses: boolean;
}

/** Non-secret-at-rest account data (stored encrypted all the same). */
export interface Kontodaten {
  v: 1;
  name: string;
  /** Device inbox token (base64url); the server only knows its SHA-256. */
  postfachToken: string;
  einstellungen: Einstellungen;
  /** Codes of invites created on this device, by server id (BA-16: „Link kopieren“ later). */
  einladungen?: Record<string, string>;
  /** „Lesebestätigungen“ (AE-23), synced between the own devices; absent = on everywhere. */
  quittungen?: Quittungswahl;
}

/** Open invite with its code if this device created it. */
export interface EigeneEinladung extends OffeneEinladung {
  code?: string;
}

export interface Einstellungen {
  /** Auto-lock after this many minutes without interaction; 0 = never. */
  sperrMinuten: number;
  /** Self-destruct default for chats without their own rule (R-08, D-02). */
  selbstloeschen: Regel;
  /** „Neue Nachricht“ push on this device (BA-09; per device, not synced). */
  push?: boolean;
  /** Tutorial after registration still to show (BA-16 T08); absent for older accounts. */
  einfuehrungOffen?: boolean;
}

export const STANDARD_EINSTELLUNGEN: Einstellungen = { sperrMinuten: 15, selbstloeschen: STANDARD_REGEL };

/** Access to the crypto worker (replaceable in tests). */
export interface KernZugriff {
  rufen: typeof kern.rufen;
  beenden: () => void;
}

export class Konto {
  daten: Kontodaten | undefined;
  /** Fires `kontakte` when contacts or requests changed (incoming Welcome). */
  readonly ereignisse = new EventTarget();
  readonly kontakte: Kontakte;
  /** Real groups (R-06). */
  readonly gruppen: Gruppen;
  /** Messaging (created with the contacts; needs an unlocked account). */
  readonly nachrichten: Nachrichten;
  private verbindung: Verbindung | undefined;
  private eingang: Promise<unknown> = Promise.resolve();

  constructor(
    readonly p: Plattform,
    readonly tresor: Tresor = new Tresor(p),
    readonly api: Api = new Api(),
    readonly k: KernZugriff = { rufen: kern.rufen, beenden: kern.beenden },
    /** Clock (ms); tests pass a fake one. */
    readonly uhr: () => number = () => Date.now(),
  ) {
    this.kontakte = new Kontakte(this.tresor);
    this.gruppen = new Gruppen(this.tresor);
    // New contact (any add path): fetch its chat once, which also subscribes to its pushes.
    this.ereignisse.addEventListener("kontakte", () => void this.neueChatsAbonnieren().catch(() => undefined));
    this.nachrichten = new Nachrichten({
      k: this.k,
      relais: () => this.relais(),
      kontakte: this.kontakte,
      gruppen: this.gruppen,
      ablage: this.tresor,
      speichern: () => this.speichern(),
      jetzt: () => this.uhr(),
      api: this.api,
      eigenerName: () => this.daten?.name ?? "",
      standardRegel: () => this.daten?.einstellungen.selbstloeschen ?? STANDARD_REGEL,
      eigeneGeraete: () => this.eigeneGeraete(),
      verbunden: () => this.istVerbunden,
      quittungen: () => this.daten?.quittungen ?? STANDARD_QUITTUNGEN,
      quittungenSpeichern: async (quittungen) => {
        if (!this.daten) throw new Error("Konto gesperrt");
        this.daten = { ...this.daten, quittungen };
        await this.tresor.schreibenJson("konto", this.daten);
      },
      einstellungUebernehmen: (selbstloeschen) => this.einstellungenSetzen({ selbstloeschen }),
      anfrageAnnehmen: async (gruppe) => {
        if ((await this.beziehungen.anfragen()).some((a) => a.gruppe === gruppe)) await this.beziehungen.annehmen(gruppe);
      },
      geaendert: () => {
        this.ereignisse.dispatchEvent(new Event("kontakte"));
        this.ereignisse.dispatchEvent(new Event("geraete"));
      },
    });
    // Own-device sync (BA-09): every stored change of contacts or groups may change an item.
    this.kontakte.beiAenderung = () => this.nachrichten.abgleichPlanen();
    this.gruppen.beiAenderung = () => this.nachrichten.abgleichPlanen();
  }

  /** Contact setup and requests (needs an unlocked account). */
  get beziehungen(): Beziehungen {
    const d = this.daten;
    if (!d) throw new Error("Konto gesperrt");
    return new Beziehungen({
      api: this.api,
      k: this.k,
      relais: () => this.relais(),
      kontakte: this.kontakte,
      ablage: this.tresor,
      speichern: () => this.speichern(),
      name: d.name,
      postfachToken: () => this.postfachToken(),
      gruppen: this.gruppen,
      eigenesWelcome: (geheimnis, welcome) => this.nachrichten.eigenesWelcome(geheimnis, welcome),
    });
  }

  /** Logged-in relay connection (opened on first use, reconnects by itself). */
  async relais(): Promise<Relais> {
    if (!this.offen) throw new Error("Konto gesperrt");
    this.verbindung ??= await this.api.verbinden((v) => this.beiRelais(v));
    await this.verbindung.bereit();
    return this.verbindung;
  }

  /** Opens the relay after unlock; incoming contact envelopes are fetched on every (re)connect. */
  verbindungStarten(): void {
    void this.relais().catch(() => undefined);
  }

  private beiRelais(v: Record<string, unknown>): void {
    if (v.typ === "verbunden" || (v.typ === "neu" && (v.ziel === "geraet" || v.ziel === "anfrage"))) {
      void this.eingangAbholen().catch(() => undefined);
    }
    if (v.typ === "verbunden") {
      this.ereignisse.dispatchEvent(new Event("verbunden"));
      this.nachrichten.abonniert.clear();
      void (async () => {
        await this.chatsAbholen();
        // Own devices (BA-09): membership in every chat and pending sync items.
        await this.nachrichten.geraeteAbgleichen();
        await this.nachrichten.abgleichen();
      })().catch(() => undefined);
    }
    if (v.typ === "neu" && v.ziel === "gruppe" && typeof v.postfach === "string") {
      const postfach = v.postfach;
      void (async () => {
        const gruppe = await this.gruppeZuPostfach(postfach);
        if (gruppe) await this.nachrichten.abholen(gruppe);
      })().catch(() => undefined);
    }
    // Ephemeral typing signal of a member (AE-23): memory only.
    if (v.typ === "tippt" && v.ziel === "gruppe" && typeof v.postfach === "string" && typeof v.daten === "string") {
      const { postfach, daten } = v as { postfach: string; daten: string };
      void (async () => {
        const gruppe = await this.gruppeZuPostfach(postfach);
        if (gruppe) await this.nachrichten.signalEmpfangen(gruppe, ausB64(daten));
      })().catch(() => undefined);
    }
  }

  /** Chat behind a group mailbox id (contact, group or the Konto-Gruppe). */
  private async gruppeZuPostfach(postfach: string): Promise<string | undefined> {
    const k = (await this.kontakte.alle()).find((x) => x.postfach.id === postfach);
    if (k) return k.gruppe;
    const g = (await this.gruppen.alle()).find((x) => x.postfach.id === postfach);
    if (g) return g.gruppe;
    const kg = (await this.nachrichten.standLesen()).kontoGruppe;
    return kg?.postfachId === postfach ? kg.gruppe : undefined;
  }

  /** Whether the relay is connected (event `verbunden` when it gets there). */
  get istVerbunden(): boolean {
    return this.verbindung?.verbunden === true;
  }

  /** Fetches chats not yet fetched on this connection (new contacts and groups). */
  async neueChatsAbonnieren(): Promise<void> {
    if (!this.offen || !this.verbindung?.verbunden) return;
    for (const g of await this.nachrichten.alleChats()) {
      if (!this.nachrichten.abonniert.has(g)) await this.nachrichten.abholen(g).catch(() => undefined);
    }
  }

  /** Fetches every chat and sends queued messages (after each (re)connect). */
  async chatsAbholen(): Promise<void> {
    if (!this.offen) return;
    for (const g of await this.nachrichten.alleChats()) {
      await this.nachrichten.abholen(g).catch(() => undefined);
      await this.nachrichten.ausgang(g).catch(() => undefined);
      await this.nachrichten.pflegen(g).catch(() => undefined);
    }
  }

  /**
   * Notification tap (AE-23): fetches `gruppe` and always fires its `chat` event, so an open
   * chat refreshes in place; then every other chat (the push does not say which one it was).
   */
  async neuLaden(gruppe?: string): Promise<void> {
    if (!this.offen) return;
    if (gruppe) await this.nachrichten.neuLaden(gruppe).catch(() => undefined);
    await this.relais();
    for (const g of await this.nachrichten.alleChats()) {
      if (g !== gruppe) await this.nachrichten.abholen(g).catch(() => undefined);
    }
  }

  /** Fetches device inbox and contact requests (serialised). */
  eingangAbholen(): Promise<unknown> {
    this.eingang = this.eingang
      .catch(() => undefined)
      .then(async () => {
        if (!this.offen) return;
        await this.beziehungen.eingangAbholen();
        await this.schluesselPruefen();
        this.ereignisse.dispatchEvent(new Event("kontakte"));
      });
    return this.eingang;
  }

  get offen(): boolean {
    return this.tresor.offen && this.daten !== undefined;
  }

  eingerichtet(): Promise<boolean> {
    return this.tresor.eingerichtet();
  }

  /** Writes the crypto state into the store (after every state change). */
  async speichern(): Promise<void> {
    const zustand = await this.k.rufen("exportieren");
    try {
      await this.tresor.schreiben("kern", zustand);
    } finally {
      wischen(zustand);
    }
    if (this.daten) await this.tresor.schreibenJson("konto", this.daten);
  }

  private async geraetAnmelden(): Promise<void> {
    const { ed25519 } = await this.k.rufen("serverschluessel");
    this.api.geraetSetzen(ed25519, (h) => this.k.rufen("anmeldungSignieren", h));
  }

  /**
   * Creates the account: fresh identity in the worker, server registration, then the local
   * store. Nothing is stored locally if the server refuses.
   */
  async registrieren(name: string, einladung: string, passphrase: string): Promise<void> {
    await this.k.rufen("neu", name);
    const token = zufall(32);
    const postfach = await sha256(token);
    const credential = await this.k.rufen("postfachausweis");
    const schluessel = await this.k.rufen("serverschluessel");
    try {
      await this.api.registrieren(name, einladung.trim(), { schluessel, credential, postfach }, (h) =>
        this.k.rufen("registrierungSignieren", h, postfach, credential),
      );
    } catch (e) {
      this.k.beenden();
      throw e;
    }
    await this.tresor.einrichten(passphrase);
    this.daten = { v: 1, name, postfachToken: b64(token), einstellungen: { ...STANDARD_EINSTELLUNGEN } };
    this.nachrichten.starten();
    wischen(token);
    await this.speichern();
    await this.geraetAnmelden();
    // The account exists now; a failed upload is retried at the next unlock.
    await this.schluesselAuffuellen().catch(() => 0);
  }

  /** Keeps 100 key packages + last resort on the server (see schluessel.ts). */
  schluesselAuffuellen(): Promise<number> {
    return auffuellen(this.api, this.k, () => this.speichern());
  }

  /** Opens store and crypto session; false for a wrong passphrase. */
  async entsperren(passphrase: string): Promise<boolean> {
    return (await this.tresor.entsperren(passphrase)) && this.oeffnen();
  }

  /** Like `entsperren` with the passkey of this device (AE-23); throws if the dialog is refused. */
  async entsperrenMitPasskey(signal?: AbortSignal): Promise<boolean> {
    return (await this.tresor.entsperrenMitPasskey(signal)) && this.oeffnen();
  }

  /** After the store is open: crypto session, account data, background work. */
  private async oeffnen(): Promise<boolean> {
    const zustand = await this.tresor.lesen("kern");
    const daten = await this.tresor.lesenJson<Kontodaten>("konto");
    if (!zustand || !daten) {
      this.tresor.sperren();
      throw new Error("Die gespeicherten Daten sind unvollständig.");
    }
    await this.k.rufen("laden", zustand);
    wischen(zustand);
    this.daten = { ...daten, einstellungen: { ...STANDARD_EINSTELLUNGEN, ...daten.einstellungen } };
    this.nachrichten.starten();
    await this.geraetAnmelden();
    void this.schluesselAuffuellen().catch(() => 0);
    void this.pushErneuern().catch(() => undefined);
    return true;
  }

  /** Key change check of all contacts (see schluesselwechsel.ts); returns the contacts. */
  async schluesselPruefen(): Promise<Kontakt[]> {
    const alle: Kontakt[] = [];
    for (const k of await this.kontakte.alle()) {
      alle.push(await schluesselPruefen(this.k, this.kontakte, k).catch(() => k));
    }
    return alle;
  }

  /** „Bestätigen“ of a key change: adopt the new keys; the contact is unverified again. */
  async schluesselBestaetigen(gruppe: string): Promise<Kontakt> {
    const k = await this.kontakte.aendern(gruppe, bestaetigen);
    return schluesselPruefen(this.k, this.kontakte, k);
  }

  /**
   * Deletes a contact: removes the group mailbox on the server (the 2-member group cannot go on
   * without it), deletes the group's MLS state locally and drops the contact.
   */
  async kontaktLoeschen(gruppe: string): Promise<void> {
    const k = await this.kontakte.zuGruppe(gruppe);
    if (!k) return;
    const relais = await this.relais();
    await relais
      .anfrage("gruppe_loeschen", { postfach: k.postfach.id, token: k.postfach.token })
      .catch((e: unknown) => {
        if (!(e instanceof ApiFehler && e.code === "nicht_gefunden")) throw e;
      });
    await this.k.rufen("gruppeLoeschen", ausB64(gruppe)).catch(() => undefined);
    await this.kontakte.entfernen(gruppe);
    await this.nachrichten.chatLoeschen(gruppe);
    await this.speichern();
    // The other own devices delete it too (sync item, BA-09).
    await this.nachrichten.eintragSetzen(`kontakt:${gruppe}`, null).catch(() => undefined);
    this.ereignisse.dispatchEvent(new Event("kontakte"));
  }

  // ---- block and report (BA-14)

  /** Blocks a contact: put on the local list, then the contact is deleted like `kontaktLoeschen`. */
  async kontaktBlockieren(gruppe: string): Promise<void> {
    const k = await this.kontakte.zuGruppe(gruppe);
    if (!k) return;
    await blockierungSetzen(this.tresor, { name: k.name, identitaet: k.identitaet });
    await this.kontaktLoeschen(gruppe);
  }

  blockierte(): Promise<Blockiert[]> {
    return blockierteLesen(this.tresor);
  }

  async blockierungAufheben(identitaet: string): Promise<void> {
    await blockierungAufheben(this.tresor, identitaet);
    await this.speichern();
  }

  /** Seals the report to the operator's key in the crypto worker and hands it to the server. */
  async melden(m: Meldung): Promise<void> {
    const schluessel = Uint8Array.from(atob(MELDESTELLE_SCHLUESSEL), (c) => c.charCodeAt(0));
    const umschlag = await this.k.rufen("meldungVerschliessen", schluessel, new TextEncoder().encode(JSON.stringify(m)));
    await this.api.meldungSenden(umschlag);
  }

  /** Own username (for reports). */
  get name(): string {
    return this.daten?.name ?? "";
  }

  /** Locks: worker terminated, data key, session and account data dropped. */
  sperren(): void {
    this.verbindung?.schliessen();
    this.verbindung = undefined;
    this.kontakte.vergessen();
    this.gruppen.vergessen();
    this.nachrichten.vergessen();
    this.k.beenden();
    this.tresor.sperren();
    this.api.vergessen();
    this.daten = undefined;
  }

  // ---- push (BA-09) ----

  /** Turns „Neue Nachricht“ pushes on for this device (asks for permission). */
  async pushEinschalten(): Promise<"an" | "verweigert" | "nicht_verfuegbar"> {
    if (!this.p.push.verfuegbar()) return "nicht_verfuegbar";
    const schluessel = await this.pushSchluessel();
    if (!schluessel) return "nicht_verfuegbar";
    const abo = await this.p.push.abonnieren(schluessel);
    if (!abo) return "verweigert";
    await this.api.pushSetzen(abo);
    await this.einstellungenSetzen({ push: true });
    return "an";
  }

  async pushAusschalten(): Promise<void> {
    await this.einstellungenSetzen({ push: false });
    await this.api.pushLoeschen().catch(() => undefined);
    await this.p.push.abbestellen().catch(() => undefined);
  }

  /** Key to subscribe with if the server serves this platform's provider, else null. */
  private async pushSchluessel(): Promise<Uint8Array<ArrayBuffer> | null> {
    const { vapid, arten } = await this.api.pushInfo();
    if (!arten.includes(this.p.push.art)) return null;
    if (this.p.push.art !== "webpush") return new Uint8Array(0);
    return vapid ? new Uint8Array(ausB64(vapid)) : null;
  }

  /** After unlock: re-sends the subscription (it may have rotated); never asks again. */
  private async pushErneuern(): Promise<void> {
    if (!this.daten?.einstellungen.push || this.p.push.erlaubnis() !== "erlaubt") return;
    const schluessel = await this.pushSchluessel();
    const abo = schluessel ? await this.p.push.abonnieren(schluessel) : null;
    if (abo) await this.api.pushSetzen(abo);
  }

  // ---- registration invites (BA-16 T10) ----

  /** Creates an invite and keeps its code locally (the server only knows its hash). */
  async einladungErstellen(): Promise<Einladung> {
    const e = await this.api.einladungErstellen();
    await this.einladungenMerken({ ...(this.daten?.einladungen ?? {}), [e.id]: e.code });
    return e;
  }

  /** Open invites from the server, with codes known on this device; forgets used ones. */
  async offeneEinladungen(): Promise<{ max: number; einladungen: EigeneEinladung[] }> {
    const { max, einladungen } = await this.api.einladungen();
    const lokal = this.daten?.einladungen ?? {};
    const behalten = Object.fromEntries(Object.entries(lokal).filter(([id]) => einladungen.some((e) => e.id === id)));
    if (Object.keys(behalten).length !== Object.keys(lokal).length) await this.einladungenMerken(behalten);
    return { max, einladungen: einladungen.map((e) => ({ ...e, code: behalten[e.id] })) };
  }

  async einladungZurueckziehen(id: string): Promise<void> {
    await this.api.einladungZurueckziehen(id);
    const rest = { ...(this.daten?.einladungen ?? {}) };
    delete rest[id];
    await this.einladungenMerken(rest);
  }

  private async einladungenMerken(einladungen: Record<string, string>): Promise<void> {
    if (!this.daten) throw new Error("Konto gesperrt");
    this.daten = { ...this.daten, einladungen };
    await this.tresor.schreibenJson("konto", this.daten);
  }

  async einstellungenSetzen(e: Partial<Einstellungen>): Promise<void> {
    if (!this.daten) throw new Error("Konto gesperrt");
    this.daten = { ...this.daten, einstellungen: { ...this.daten.einstellungen, ...e } };
    await this.tresor.schreibenJson("konto", this.daten);
    if (e.selbstloeschen) this.nachrichten.abgleichPlanen();
  }

  // ---- own devices (BA-09) ----

  /** MLS device ids (base64url) of all devices of this account on the server. */
  async eigeneGeraete(): Promise<string[]> {
    const ids: string[] = [];
    for (const g of await this.api.geraeteListe()) ids.push(b64(await this.k.rufen("ausweisGeraet", g.ausweis)));
    return ids;
  }

  /** Device list for „Geräte“: server id, MLS id, synced name, day added, this device. */
  async geraete(): Promise<Geraeteeintrag[]> {
    const s = await this.nachrichten.standLesen();
    const aus: Geraeteeintrag[] = [];
    for (const g of await this.api.geraeteListe()) {
      const id = b64(await this.k.rufen("ausweisGeraet", g.ausweis));
      const name = geraetenameLesen(s.eintraege[`geraet:${id}`]?.w);
      aus.push({ id: g.id, geraet: id, name: name ?? "", tag: g.tag, dieses: g.dieses });
    }
    return aus;
  }

  async geraetUmbenennen(geraet: string, name: string): Promise<void> {
    const n = name.trim();
    if (!n || n.length > 40) throw new KopplungsFehler("Der Gerätename muss 1 bis 40 Zeichen haben.");
    await this.nachrichten.eintragSetzen(`geraet:${geraet}`, { name: n });
    this.ereignisse.dispatchEvent(new Event("geraete"));
  }

  /**
   * „Gerät entfernen“: the server drops the device (sessions, key packages, inbox, no further
   * delivery), then its leaves leave every chat by commit, so it cannot read the next epoch.
   */
  async geraetEntfernen(e: Geraeteeintrag): Promise<string[]> {
    if (e.dieses) throw new KopplungsFehler("Dieses Gerät kannst du hier nicht entfernen.");
    await this.api.geraetEntfernen(e.id);
    const offen = await this.nachrichten.geraeteAbgleichen();
    await this.nachrichten.eintragSetzen(`geraet:${e.geraet}`, null).catch(() => undefined);
    this.ereignisse.dispatchEvent(new Event("geraete"));
    return offen;
  }

  /** New device, step 1: QR text and channel. */
  async kopplungStarten(): Promise<{ qr: string; kanal: Uint8Array }> {
    const c = await this.k.rufen("kopplungStarten");
    return { qr: kopplungQrKodieren(c.code), kanal: c.kanal };
  }

  /** New device, step 2: waits for the existing device's package (undefined after 10 min). */
  kopplungAbwarten(kanal: Uint8Array, signal?: AbortSignal): Promise<Uint8Array | undefined> {
    return abfragen(() => this.api.kopplungAbholen(kanal), { signal, bis: KOPPLUNG_MS });
  }

  /**
   * New device, step 3: opens the package, joins the account with the ticket, sets up the
   * local store with `passphrase`, uploads key packages and takes over the sync snapshot.
   */
  async kopplungAbschliessen(umschlag: Uint8Array, passphrase: string): Promise<void> {
    let d: Kopplungsdaten;
    try {
      const roh = await this.k.rufen("kopplungAbschliessen", umschlag);
      d = JSON.parse(new TextDecoder().decode(roh)) as Kopplungsdaten;
      if (d.v !== 1 || typeof d.ticket !== "string") throw new Error("Kopplungsdaten");
    } catch {
      this.k.beenden();
      throw new KopplungsFehler("Die Kopplung ist fehlgeschlagen. Bitte zeige einen neuen Code an.");
    }
    const name = await this.k.rufen("benutzername");
    const token = zufall(32);
    const postfach = await sha256(token);
    const credential = await this.k.rufen("postfachausweis");
    const schluessel = await this.k.rufen("serverschluessel");
    const ticket = ausB64(d.ticket);
    try {
      await this.api.geraetHinzufuegen(ticket, { schluessel, credential, postfach }, (h) =>
        this.k.rufen("geraetSignieren", h, postfach, credential, ticket),
      );
    } catch (e) {
      this.k.beenden();
      throw e;
    }
    await this.tresor.einrichten(passphrase);
    this.daten = { v: 1, name, postfachToken: b64(token), einstellungen: { ...STANDARD_EINSTELLUNGEN } };
    wischen(token);
    await this.speichern();
    await this.geraetAnmelden();
    this.nachrichten.starten();
    await this.nachrichten.kopplungUebernehmen(d);
    const ich = await this.nachrichten.geraetId();
    await this.nachrichten.eintragSetzen(`geraet:${ich}`, { name: standardGeraetename(navigator.userAgent) });
    await this.speichern();
    // The existing device waits for these to add this device to every chat.
    await this.schluesselAuffuellen().catch(() => 0);
  }

  /**
   * Existing device: answers a new device's linking QR, then adds the new device to every
   * chat once it has registered. `schritt` reports progress for the UI.
   */
  async geraetKoppeln(
    qrText: string,
    schritt: (s: "gesendet" | "einbinden" | "fertig") => void = () => undefined,
    signal?: AbortSignal,
  ): Promise<{ offen: string[] }> {
    const q = kopplungQrLesen(qrText);
    if (!q) throw new KopplungsFehler("Das ist kein Kopplungscode dieser App.");
    const vorher = new Set(await this.eigeneGeraete());
    const ich = await this.nachrichten.geraetId();
    const s = await this.nachrichten.standLesen();
    if (!s.eintraege[`geraet:${ich}`]) {
      await this.nachrichten.eintragSetzen(`geraet:${ich}`, { name: standardGeraetename(navigator.userAgent) });
    }
    const ticket = await this.api.geraeteTicket();
    const daten = new TextEncoder().encode(JSON.stringify(await this.nachrichten.kopplungsdaten(ticket)));
    let umschlag: Uint8Array;
    try {
      umschlag = await this.k.rufen("kopplungVerschliessen", q.code, daten);
    } catch {
      throw new KopplungsFehler("Der Kopplungscode ist ungültig.");
    }
    await this.api.kopplungAblegen(q.kanal, new Uint8Array(umschlag));
    schritt("gesendet");
    const neu = await abfragen(
      async () => {
        const ids = await this.eigeneGeraete();
        return ids.some((id) => !vorher.has(id)) ? ids : undefined;
      },
      { signal, bis: KOPPLUNG_MS },
    );
    if (!neu) throw new KopplungsFehler("Das neue Gerät hat sich nicht gemeldet. Bitte versuche es noch einmal.");
    schritt("einbinden");
    // The new device uploads its key packages right after joining; retry until they are there.
    let offen: string[] = [];
    for (let i = 0; i < 30; i++) {
      offen = await this.nachrichten.geraeteAbgleichen(neu);
      if (!offen.length) break;
      await warten(ABFRAGE_MS, signal);
    }
    this.ereignisse.dispatchEvent(new Event("geraete"));
    schritt("fertig");
    return { offen };
  }

  passphraseAendern(alt: string, neu: string): Promise<boolean> {
    return this.tresor.passphraseAendern(alt, neu);
  }

  /** Deletes the account on the server, then everything local. */
  async loeschen(): Promise<void> {
    await this.api.kontoLoeschen();
    this.sperren();
    await this.tresor.loeschen();
  }

  /** Device inbox token (for the relay, BA-07). */
  postfachToken(): Uint8Array {
    if (!this.daten) throw new Error("Konto gesperrt");
    return ausB64(this.daten.postfachToken);
  }
}
