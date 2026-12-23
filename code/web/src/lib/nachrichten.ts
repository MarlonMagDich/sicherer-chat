// Messaging facade (R-05, R-08, R-10). Every contact is a 2-member MLS group (all devices of both
// accounts are leaves); its server mailbox has a fixed random id and a delivery token that
// rotates with every epoch. Receive side: empfangen.ts; send side: senden.ts; data model and
// content format: inhalt.ts.
//
// Local storage: one encrypted Tresor record `chat:<group id>` per chat (messages, queue, reader
// id, rule).
import { pausiert } from "./kontakte";
import { abgelaufen, FEGEN_MS, STANDARD_REGEL, type Regel } from "./selbstloeschen";
import { Kontogruppe } from "./kontogruppe";
import {
  CHAT,
  DATEI,
  DATEI_ALT,
  inhaltKodieren,
  ziel,
  type Chat,
  type Chatzeile,
  type Nachricht,
} from "./inhalt";
import { ApiFehler } from "./api";
import { ausB64, b64, zufall } from "./bytes";
import { geleseneIds, gelesenEinreihen, sendenErlaubt } from "./quittungen";
import { DateiFehler, entschluesseln } from "./dateien";

export * from "./inhalt";
export type { NachrichtenUmgebung } from "./empfangen";

/**
 * Most `tippt` between two stored messages of this device: each one uses a sender-ratchet
 * generation that offline members never see, and MLS refuses jumps above 2000 (kern
 * `MAX_VORAUS`); half of it keeps durable delivery intact.
 */
export const MAX_TIPPT_OHNE_EINWURF = 1000;

/** Read-receipt setting of one chat for the UI. */
export interface Quittungseinstellung {
  /** Own effective switch in this chat. */
  an: boolean;
  /** Per-chat override; undefined = follows the global switch. */
  eigeneWahl?: boolean;
  global: boolean;
  /** 1:1: the contact has them off, so neither side sees any. */
  partnerAus: boolean;
}

export class Nachrichten extends Kontogruppe {
  private tippTakt = new Map<string, ReturnType<typeof setTimeout>>();
  private feger: ReturnType<typeof setInterval> | undefined;

  /** Forgets decrypted chats and stops retries (lock). */
  override vergessen(): void {
    super.vergessen();
    this.gesperrt = true;
    clearInterval(this.feger);
    for (const w of this.wiederholung.values()) clearTimeout(w.timer);
    this.wiederholung.clear();
    for (const t of this.tippTakt.values()) clearTimeout(t);
    this.tippTakt.clear();
    this.tippzustand.leeren();
    this.chats.clear();
  }

  /** After unlock: self-destruct sweep now and every minute. */
  starten(): void {
    this.gesperrt = false;
    clearInterval(this.feger);
    this.feger = setInterval(() => void this.fegen().catch(() => undefined), FEGEN_MS);
    void this.fegen().catch(() => undefined);
  }

  /** Active self-destruct rule of a chat (per-chat setting, else the default). */
  regel(c: Chat): Regel {
    return c.regel?.regel ?? this.u.standardRegel?.() ?? STANDARD_REGEL;
  }

  /** Deletes expired messages in every chat (R-08); returns how many. */
  fegen(): Promise<number> {
    return this.reihe(async () => {
      if (this.gesperrt) return 0;
      const jetzt = this.jetzt();
      let anzahl = 0;
      for (const gruppe of await this.alleChats()) {
        const c = await this.chat(gruppe);
        const r = this.regel(c);
        const bleiben = c.nachrichten.filter((n) => !abgelaufen(n, r, jetzt));
        if (bleiben.length === c.nachrichten.length) continue;
        const weg = c.nachrichten.filter((n) => !bleiben.includes(n));
        anzahl += weg.length;
        c.nachrichten = bleiben;
        await this.sichern(c);
        // The decrypted local copies of their files go with them.
        await this.dateienEntfernen(c.gruppe, weg);
      }
      return anzahl;
    });
  }

  /** Notification tap (AE-23): fetch now; the `chat` event comes even offline or without news. */
  async neuLaden(gruppe: string): Promise<void> {
    try {
      await this.abholen(gruppe);
    } finally {
      this.ereignisse.dispatchEvent(new CustomEvent("chat", { detail: gruppe }));
    }
  }

  /** Like `abholen`; receipts that became due meanwhile go out in the background. */
  override async abholen(gruppe: string): Promise<void> {
    await super.abholen(gruppe);
    if ((await this.chat(gruppe)).steuerAusgang?.length) void this.ausgang(gruppe).catch(() => undefined);
  }

  // ---- chat signals (AE-23) ----

  async quittungen(gruppe: string): Promise<Quittungseinstellung> {
    const w = this.quittungswahl();
    const c = await this.chat(gruppe);
    const t = await this.teilnahme(gruppe);
    return {
      an: this.quittungenAn(gruppe),
      eigeneWahl: w.chats[gruppe],
      global: w.global,
      partnerAus: !!t.kontakt && !!c.quittungenAusVon?.length,
    };
  }

  /** The global „Lesebestätigungen“ switch. */
  get quittungenGlobal(): boolean {
    return this.quittungswahl().global;
  }

  /** Ids of own messages everyone required has read (empty while receipts are off). */
  async gelesene(gruppe: string): Promise<Set<string>> {
    return geleseneIds(await this.chat(gruppe), await this.teilnahme(gruppe), this.quittungenAn(gruppe));
  }

  /**
   * The user is typing (`true`) or stopped / cleared the field (`false`); call on every input
   * change. Throttled; nothing is sent while receipts are off or offline (never queued).
   */
  tippen(gruppe: string, tippt: boolean): void {
    if (this.gesperrt) return;
    this.tippzustand.eingabe(gruppe, tippt, this.jetzt());
    this.tippenTakt(gruppe);
  }

  /** (Re)starts the timer for the next own signal of a chat; it ends once nothing is open. */
  private tippenTakt(gruppe: string): void {
    clearTimeout(this.tippTakt.get(gruppe));
    this.tippTakt.delete(gruppe);
    const ms = this.tippzustand.warten(gruppe, this.jetzt());
    if (ms === undefined || this.gesperrt) return;
    const lauf = async () => {
      await this.reihe(() => this.tippenSenden(gruppe)).catch(() => undefined);
      this.tippenTakt(gruppe);
    };
    this.tippTakt.set(gruppe, setTimeout(() => void lauf(), ms));
  }

  private async tippenSenden(gruppe: string): Promise<void> {
    if (this.gesperrt) return;
    // Decided here, right before the dispatch: a wait in the queue counts towards the gap.
    const tippt = this.tippzustand.sendenFaellig(gruppe, this.jetzt());
    if (tippt === undefined || !this.u.verbunden?.()) return;
    const t = await this.teilnahme(gruppe);
    const c = await this.chat(gruppe);
    const anzahl = c.tipptSeitEinwurf ?? 0;
    if (t.pausiert || c.beendet || c.gestoert || c.offenerCommit || anzahl >= MAX_TIPPT_OHNE_EINWURF) return;
    if (!sendenErlaubt(c, t, this.quittungenAn(gruppe))) return;
    const i = { v: 2, art: "tippt", id: b64(zufall(16)), zeit: this.jetzt(), tippt, an: true } as const;
    const daten = await this.u.k.rufen("senden", ausB64(gruppe), inhaltKodieren(i));
    c.tipptSeitEinwurf = anzahl + 1;
    await this.u.speichern();
    await this.schreiben(c);
    const relais = await this.u.relais();
    // The answer is not awaited: a slow reply must not hold up the chat.
    void relais.anfrage("tippt", { ...ziel(t), daten: b64(daten) }).catch(() => undefined);
  }

  /**
   * Marks all received messages of a chat as viewed now (chat open and visible) and, with read
   * receipts on for both, reports them in the background.
   */
  async ansehen(gruppe: string): Promise<void> {
    const melden = await this.reihe(async () => {
      const c = await this.chat(gruppe);
      const jetzt = this.jetzt();
      let neu = false;
      for (const n of c.nachrichten) {
        if (n.angesehen === undefined) {
          n.angesehen = jetzt;
          neu = true;
        }
      }
      const gelesen = gelesenEinreihen(c, await this.teilnahme(gruppe), this.quittungenAn(gruppe), jetzt);
      if (neu || gelesen) await this.sichern(c);
      return gelesen;
    });
    if (melden) void this.ausgang(gruppe).catch(() => undefined);
  }

  /** Chat list: contacts and groups with last message, unread count; newest activity first. */
  async uebersicht(): Promise<Chatzeile[]> {
    const zeilen: Chatzeile[] = [];
    const zeile = (c: Chat, angelegt: number) => ({
      gruppe: c.gruppe,
      letzte: c.nachrichten.at(-1),
      ungelesen: c.nachrichten.filter((n) => !n.eigen && n.angesehen === undefined).length,
      aktivitaet: Math.max(c.aktivitaet, angelegt),
      beendet: c.beendet === true,
      gestoert: c.gestoert === true,
    });
    for (const k of await this.u.kontakte.alle()) {
      const c = await this.chat(k.gruppe);
      zeilen.push({ ...zeile(c, k.angelegt), titel: k.name, kontakt: k, pausiert: pausiert(k) });
    }
    for (const g of await this.u.gruppen.alle()) {
      const c = await this.chat(g.gruppe);
      zeilen.push({ ...zeile(c, g.angelegt), titel: g.name, gruppeneintrag: g, pausiert: false });
    }
    return zeilen.sort((a, b) => b.aktivitaet - a.aktivitaet || a.titel.localeCompare(b.titel, "de"));
  }

  private ladend = new Map<string, Promise<Uint8Array>>();

  /**
   * Content of an attached file (R-07): the local copy, or download → hash check → decrypt →
   * local copy (Tresor, encrypted at rest) → ack, so the server can drop the blob after the
   * last recipient device. Never a server-side preview.
   */
  dateiLaden(gruppe: string, nachricht: string): Promise<Uint8Array> {
    let p = this.ladend.get(nachricht);
    if (!p) {
      p = this.dateiLadenJetzt(gruppe, nachricht).finally(() => this.ladend.delete(nachricht));
      this.ladend.set(nachricht, p);
    }
    return p;
  }

  private async dateiLadenJetzt(gruppe: string, id: string): Promise<Uint8Array> {
    const c = await this.chat(gruppe);
    const n = c.nachrichten.find((x) => x.id === id);
    if (!n?.datei) throw new DateiFehler("Die Datei gibt es nicht mehr.");
    const api = this.u.api;
    const lokal = await this.lokaleDatei(gruppe, id);
    if (lokal) {
      if (!n.eigen && !n.quittiert && api) await this.quittieren(c, n).catch(() => undefined);
      return lokal;
    }
    if (!api) throw new DateiFehler("Keine Verbindung zum Server.");
    let blob: Uint8Array<ArrayBuffer>;
    try {
      blob = await api.dateiLaden(n.datei.ref, c.leser);
    } catch (e) {
      if (e instanceof ApiFehler && e.code === "nicht_gefunden") {
        throw new DateiFehler("Die Datei ist nicht mehr auf dem Server (abgeholt oder älter als 4 Tage).");
      }
      throw e;
    }
    const inhalt = await entschluesseln(blob, ausB64(n.datei.schluessel), ausB64(n.datei.hash));
    // The message may have been deleted meanwhile (self-destruct): keep nothing then.
    if (!(await this.chat(gruppe)).nachrichten.some((x) => x.id === id)) return inhalt;
    await this.u.ablage.schreiben(DATEI(gruppe, id), inhalt);
    if (!n.eigen) await this.quittieren(c, n).catch(() => undefined);
    return inhalt;
  }

  /** Cached copy under the group-bound key; a copy under the old id-only key is moved once. */
  private async lokaleDatei(gruppe: string, id: string): Promise<Uint8Array | undefined> {
    const lokal = await this.u.ablage.lesen(DATEI(gruppe, id));
    if (lokal) return lokal;
    const alt = await this.u.ablage.lesen(DATEI_ALT(id));
    if (!alt) return undefined;
    await this.u.ablage.schreiben(DATEI(gruppe, id), alt);
    await this.u.ablage.entfernen(DATEI_ALT(id));
    return alt;
  }

  private async quittieren(c: Chat, n: Nachricht): Promise<void> {
    if (!n.datei) return;
    await this.u.api?.dateiQuittieren(n.datei.ref, c.leser);
    await this.reihe(async () => {
      n.quittiert = true;
      await this.sichern(c);
    });
  }

  /** Removes the local chat (contact deleted), with the cached files. */
  async chatLoeschen(gruppe: string): Promise<void> {
    await this.dateienEntfernen(gruppe, (await this.chat(gruppe)).nachrichten);
    this.chats.delete(gruppe);
    await this.u.ablage.entfernen(CHAT(gruppe));
  }
}
