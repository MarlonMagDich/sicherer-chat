// Account of this device: crypto session in the worker, encrypted store, server API.
//
// Records in the store: `kern` (state export of the crypto core) and `konto` (Kontodaten).
// Locking terminates the crypto worker (all wasm memory gone), drops the data key, the server
// session and the device signer; nothing decrypted stays reachable.
import * as kern from "../kern";
import type { Plattform } from "../plattform";
import { Api, ApiFehler, type Verbindung } from "./api";
import { Beziehungen, type Relais } from "./beziehung";
import { b64, ausB64, sha256, wischen, zufall } from "./bytes";
import { auffuellen } from "./schluessel";
import { bestaetigen, Kontakte, type Kontakt } from "./kontakte";
import { Nachrichten } from "./nachrichten";
import { Gruppen } from "./gruppenliste";
import { STANDARD_REGEL, type Regel } from "./selbstloeschen";
import { schluesselPruefen } from "./schluesselwechsel";
import { Tresor } from "./speicher";

/** Non-secret-at-rest account data (stored encrypted all the same). */
export interface Kontodaten {
  v: 1;
  name: string;
  /** Device inbox token (base64url); the server only knows its SHA-256. */
  postfachToken: string;
  einstellungen: Einstellungen;
}

export interface Einstellungen {
  /** Auto-lock after this many minutes without interaction; 0 = never. */
  sperrMinuten: number;
  /** Self-destruct default for chats without their own rule (R-08, D-02). */
  selbstloeschen: Regel;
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
    });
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
      this.nachrichten.abonniert.clear();
      void this.chatsAbholen().catch(() => undefined);
    }
    if (v.typ === "neu" && v.ziel === "gruppe" && typeof v.postfach === "string") {
      const postfach = v.postfach;
      void (async () => {
        const k = (await this.kontakte.alle()).find((x) => x.postfach.id === postfach);
        const g = k ? undefined : (await this.gruppen.alle()).find((x) => x.postfach.id === postfach);
        const gruppe = k?.gruppe ?? g?.gruppe;
        if (gruppe) await this.nachrichten.abholen(gruppe);
      })().catch(() => undefined);
    }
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
    if (!(await this.tresor.entsperren(passphrase))) return false;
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
    this.ereignisse.dispatchEvent(new Event("kontakte"));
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

  async einstellungenSetzen(e: Partial<Einstellungen>): Promise<void> {
    if (!this.daten) throw new Error("Konto gesperrt");
    this.daten = { ...this.daten, einstellungen: { ...this.daten.einstellungen, ...e } };
    await this.tresor.schreibenJson("konto", this.daten);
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
