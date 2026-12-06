// Chat data model and the plaintext format inside MLS application messages (see protokoll.md).
import type { Gruppenpostfach, Kontakt } from "./kontakte";
import type { Gruppeneintrag } from "./gruppenliste";
import { regelGueltig, type Regel } from "./selbstloeschen";
import { dateiinfoLesen, type Dateiinfo } from "./dateien";
import type { OffenerCommit, Updatezaehler } from "./epochen";

/** Delivery state of an own message (R-05: delivery = server ack only, no read receipts). */
export type Zustellung = "wird_gesendet" | "gesendet" | "zugestellt";

export interface Nachricht {
  /** 16 random bytes (base64url), chosen by the sender; duplicates are dropped. */
  id: string;
  eigen: boolean;
  text: string;
  /** Sender's clock, ms. */
  zeit: number;
  /** Local time the message arrived (own: created), ms. */
  empfangen: number;
  /** Local time the message was first shown, ms (own messages: at send). */
  angesehen?: number;
  /** Own messages only. */
  zustand?: Zustellung;
  /** Server sequence number of the own deposit. */
  seq?: number;
  /** Group chats: sender's username (from the co-signed device credential; chosen by its account). */
  absender?: string;
  /** Group chats: sender's account identity (base64url); the only basis for showing a contact (PC-01). */
  absenderIdentitaet?: string;
  /** Attached image or file (`text` is then the optional caption). */
  datei?: Dateiinfo;
  /** Received file: download acknowledged to the server. */
  quittiert?: boolean;
}

export interface Chat {
  v: 1;
  gruppe: string;
  /** Random reader id for this group mailbox (acks are counted per device, unlinkable). */
  leser: string;
  nachrichten: Nachricht[];
  /** Server seqs of own deposits; skipped (but acked) when fetched back. */
  eigeneSeqs: number[];
  /** Last activity (ms) for sorting the chat list. */
  aktivitaet: number;
  /** The group mailbox is gone (contact deleted the chat). */
  beendet?: boolean;
  /** Update policy counter (see epochen.ts). */
  update?: Updatezaehler;
  /** Own commit whose server answer was lost. */
  offenerCommit?: OffenerCommit;
  /** Per-chat self-destruct rule (synced via control message). */
  regel?: Chatregel;
  /** Own control messages not yet deposited. */
  steuerAusgang?: Inhalt[];
  /** Group: proposals (e.g. a leave) stored in the kern, waiting for a commit. */
  vorschlaege?: boolean;
  /** Welcome envelopes of acked own commits not yet delivered. */
  welcomeAusgang?: { postfach: string; daten: string }[];
  /**
   * A commit the server ordered (and whose `neuer_token` it took) could not be processed: the
   * members cannot follow the server any more, nothing is sent in this chat (PB-01).
   */
  gestoert?: boolean;
}

/** One row of the chat list: a contact (1:1) or a group. */
export interface Chatzeile {
  gruppe: string;
  titel: string;
  kontakt?: Kontakt;
  gruppeneintrag?: Gruppeneintrag;
  letzte?: Nachricht;
  ungelesen: number;
  aktivitaet: number;
  /** Key change not yet acknowledged (R-04). */
  pausiert: boolean;
  beendet: boolean;
  /** See `Chat.gestoert`. */
  gestoert: boolean;
}

/** Plaintext inside the MLS application message (UTF-8 JSON, padded by the kern). */
export type Inhalt =
  | { v: 1; art: "text"; id: string; zeit: number; text: string }
  /** Image or file: key, hash and capability of the encrypted blob, optional caption. */
  | { v: 1; art: "datei"; id: string; zeit: number; text: string; datei: Dateiinfo }
  /** Per-chat self-destruct rule for both sides; `null` = back to each side's default. */
  | { v: 1; art: "regel"; id: string; zeit: number; regel: Regel | null }
  /** Own-device sync items, only inside the „Konto-Gruppe“ (BA-09, abgleich.ts). */
  | { v: 1; art: "abgleich"; id: string; zeit: number; eintraege: unknown[] };

/** Maximum sync items per message. */
export const MAX_ABGLEICH = 5000;

/** Per-chat rule with its origin (last writer wins: later `zeit`, then larger `id`). */
export interface Chatregel {
  regel: Regel | null;
  zeit: number;
  id: string;
}

/** Max characters of one text message (fits the 16 KiB padding bucket). */
export const MAX_TEXT = 4000;

export const CHAT = (gruppe: string) => `chat:${gruppe}`;
/**
 * Local cache of a decrypted file (Tresor record, encrypted at rest). Keyed by group and
 * message id: the id is chosen by the sender and only unique within one chat (PC-02).
 */
export const DATEI = (gruppe: string, nachricht: string) => `datei:${gruppe}:${nachricht}`;
/** Cache key before PC-02 (message id only); read once and moved, removed with the message. */
export const DATEI_ALT = (nachricht: string) => `datei:${nachricht}`;
export const MAX_EIGENE_SEQS = 500;

export function inhaltKodieren(i: Inhalt): Uint8Array {
  return new TextEncoder().encode(JSON.stringify(i));
}

/** Parses and validates a decrypted payload; undefined for anything unknown or malformed. */
export function inhaltLesen(d: Uint8Array): Inhalt | undefined {
  let v: unknown;
  try {
    v = JSON.parse(new TextDecoder("utf-8", { fatal: true }).decode(d));
  } catch {
    return undefined;
  }
  if (!v || typeof v !== "object") return undefined;
  const o = v as Record<string, unknown>;
  if (o.v !== 1 || typeof o.id !== "string" || o.id.length > 32 || typeof o.zeit !== "number") return undefined;
  if (o.art === "text" && typeof o.text === "string" && o.text.length <= MAX_TEXT) {
    return { v: 1, art: "text", id: o.id, zeit: o.zeit, text: o.text };
  }
  if (o.art === "datei" && typeof o.text === "string" && o.text.length <= MAX_TEXT) {
    const datei = dateiinfoLesen(o.datei);
    if (datei) return { v: 1, art: "datei", id: o.id, zeit: o.zeit, text: o.text, datei };
  }
  if (o.art === "abgleich" && Array.isArray(o.eintraege) && o.eintraege.length <= MAX_ABGLEICH) {
    return { v: 1, art: "abgleich", id: o.id, zeit: o.zeit, eintraege: o.eintraege as unknown[] };
  }
  if (o.art === "regel") {
    if (o.regel === null) return { v: 1, art: "regel", id: o.id, zeit: o.zeit, regel: null };
    const r = o.regel as Record<string, unknown> | undefined;
    if (r && typeof r === "object") {
      const regel = { nachAnsehen: Number(r.nachAnsehen), ungesehen: Number(r.ungesehen) };
      if (regelGueltig(regel)) return { v: 1, art: "regel", id: o.id, zeit: o.zeit, regel };
    }
  }
  return undefined;
}

/** Last writer wins (later time, then larger id); true if the rule changed. */
export function regelUebernehmen(c: Chat, neu: Chatregel): boolean {
  const alt = c.regel;
  if (alt && (alt.zeit > neu.zeit || (alt.zeit === neu.zeit && alt.id >= neu.id))) return false;
  c.regel = neu;
  return true;
}

/** Group mailbox access fields for relay requests. */
export function ziel(t: { postfach: Gruppenpostfach }): { ziel: "gruppe"; postfach: string; token: string } {
  return { ziel: "gruppe", postfach: t.postfach.id, token: t.postfach.token };
}

/** Chat partner of a group id: a contact (1:1) or a real group. */
export interface Teilnahme {
  postfach: Gruppenpostfach;
  /** Sending blocked (contact key change, group left). */
  pausiert: boolean;
  kontakt?: Kontakt;
  gruppe?: Gruppeneintrag;
  /** The „Konto-Gruppe“ of the own devices (BA-09). */
  konto?: true;
}
