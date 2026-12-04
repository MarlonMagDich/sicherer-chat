// 1:1 messaging (R-05, R-10). Every contact is a 2-member MLS group (all devices of both
// accounts are leaves); its server mailbox has a fixed random id and a delivery token that
// rotates with every epoch.
//
// Send: content (see `Inhalt`) → MLS encrypt + pad in the kern (PrivateMessage, aad = version)
//   → `einwerfen` into the group mailbox with the current token, no sender identity.
// Receive: `abholen` from the reader cursor (per-group random `leser` id) → MLS decrypt → the
//   sender leaf must be one of the contact's known devices (same account identity and leaf key)
//   or one of this account's own devices; anything else is dropped → store → `quittieren`.
//
// Local storage: one encrypted Tresor record `chat:<group id>` per chat (messages, queue, reader
// id). The kern state is saved before an ack, so an acked item is never lost.
import { ApiFehler, wartezeit } from "./api";
import { ausB64, b64, zufall } from "./bytes";
import { gleich } from "./beziehung";
import type { Relais } from "./beziehung";
import type { KernZugriff } from "./konto";
import { pausiert, type JsonAblage, type Kontakt, type Kontakte } from "./kontakte";
import { schluesselPruefen } from "./schluesselwechsel";
import { abgelaufen, FEGEN_MS, regelGueltig, STANDARD_REGEL, type Regel } from "./selbstloeschen";
import { updateErfolgt, updateFaellig, type OffenerCommit, type Updatezaehler } from "./epochen";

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
}

/** One row of the chat list. */
export interface Chatzeile {
  kontakt: Kontakt;
  letzte?: Nachricht;
  ungelesen: number;
  aktivitaet: number;
  /** Key change not yet acknowledged (R-04). */
  pausiert: boolean;
  beendet: boolean;
}

/** Plaintext inside the MLS application message (UTF-8 JSON, padded by the kern). */
export type Inhalt =
  | { v: 1; art: "text"; id: string; zeit: number; text: string }
  /** Per-chat self-destruct rule for both sides; `null` = back to each side's default. */
  | { v: 1; art: "regel"; id: string; zeit: number; regel: Regel | null };

/** Per-chat rule with its origin (last writer wins: later `zeit`, then larger `id`). */
export interface Chatregel {
  regel: Regel | null;
  zeit: number;
  id: string;
}

/** Max characters of one text message (fits the 16 KiB padding bucket). */
export const MAX_TEXT = 4000;

export interface NachrichtenUmgebung {
  k: KernZugriff;
  relais: () => Promise<Relais>;
  kontakte: Kontakte;
  ablage: JsonAblage & { entfernen(name: string): Promise<void> };
  /** Saves the crypto state. */
  speichern: () => Promise<void>;
  jetzt?: () => number;
  /** Self-destruct default from the settings. */
  standardRegel?: () => Regel;
}

const CHAT = (gruppe: string) => `chat:${gruppe}`;
const MAX_EIGENE_SEQS = 500;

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
function ziel(k: Kontakt): { ziel: "gruppe"; postfach: string; token: string } {
  return { ziel: "gruppe", postfach: k.postfach.id, token: k.postfach.token };
}

export class Nachrichten {
  /** Fires `chat` (CustomEvent, detail = group id) when a chat changed. */
  readonly ereignisse = new EventTarget();
  private chats = new Map<string, Chat>();
  private kette: Promise<unknown> = Promise.resolve();
  private wiederholung = new Map<string, { versuch: number; timer: ReturnType<typeof setTimeout> }>();
  private gesperrt = false;
  private feger: ReturnType<typeof setInterval> | undefined;
  /** Group mailboxes fetched on the current connection (the server pushes `neu` for them). */
  readonly abonniert = new Set<string>();

  constructor(private readonly u: NachrichtenUmgebung) {}

  jetzt(): number {
    return this.u.jetzt?.() ?? Date.now();
  }

  /** Runs `f` after all earlier operations (kern state and chat records stay consistent). */
  protected reihe<T>(f: () => Promise<T>): Promise<T> {
    const p = this.kette.catch(() => undefined).then(f);
    this.kette = p;
    return p;
  }

  /** Forgets decrypted chats and stops retries (lock). */
  vergessen(): void {
    this.gesperrt = true;
    clearInterval(this.feger);
    for (const w of this.wiederholung.values()) clearTimeout(w.timer);
    this.wiederholung.clear();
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
      for (const k of await this.u.kontakte.alle()) {
        const c = await this.chat(k.gruppe);
        const r = this.regel(c);
        const bleiben = c.nachrichten.filter((n) => !abgelaufen(n, r, jetzt));
        if (bleiben.length === c.nachrichten.length) continue;
        anzahl += c.nachrichten.length - bleiben.length;
        c.nachrichten = bleiben;
        await this.sichern(c);
      }
      return anzahl;
    });
  }

  async chat(gruppe: string): Promise<Chat> {
    let c = this.chats.get(gruppe);
    if (!c) {
      c = (await this.u.ablage.lesenJson<Chat>(CHAT(gruppe))) ?? {
        v: 1,
        gruppe,
        leser: b64(zufall(16)),
        nachrichten: [],
        eigeneSeqs: [],
        aktivitaet: 0,
        update: updateErfolgt(this.jetzt()),
      };
      this.chats.set(gruppe, c);
    }
    return c;
  }

  protected async sichern(c: Chat): Promise<void> {
    await this.u.ablage.schreibenJson(CHAT(c.gruppe), c);
    this.ereignisse.dispatchEvent(new CustomEvent("chat", { detail: c.gruppe }));
  }

  /**
   * Sets the self-destruct rule of a chat for both sides (`null` = defaults again). Applied
   * locally at once and sent as an encrypted control message in the group.
   */
  async regelSetzen(gruppe: string, regel: Regel | null): Promise<void> {
    if (regel && !regelGueltig(regel)) throw new Error("Ungültige Regel");
    await this.reihe(async () => {
      const c = await this.chat(gruppe);
      // Later than the rule in force, even with a lagging or equal clock: the newest choice wins.
      const zeit = Math.max(this.jetzt(), (c.regel?.zeit ?? 0) + 1);
      const i: Inhalt = { v: 1, art: "regel", id: b64(zufall(16)), zeit, regel };
      regelUebernehmen(c, { regel, zeit: i.zeit, id: i.id });
      c.steuerAusgang = [...(c.steuerAusgang ?? []), i];
      await this.sichern(c);
    });
    await this.ausgang(gruppe).catch(() => undefined);
  }

  /** Marks all received messages of a chat as viewed now (chat open and visible). */
  ansehen(gruppe: string): Promise<void> {
    return this.reihe(async () => {
      const c = await this.chat(gruppe);
      const jetzt = this.jetzt();
      let neu = false;
      for (const n of c.nachrichten) {
        if (n.angesehen === undefined) {
          n.angesehen = jetzt;
          neu = true;
        }
      }
      if (neu) await this.sichern(c);
    });
  }

  /** Chat list: every contact with last message, unread count; newest activity first. */
  async uebersicht(): Promise<Chatzeile[]> {
    const zeilen: Chatzeile[] = [];
    for (const k of await this.u.kontakte.alle()) {
      const c = await this.chat(k.gruppe);
      zeilen.push({
        kontakt: k,
        letzte: c.nachrichten.at(-1),
        ungelesen: c.nachrichten.filter((n) => !n.eigen && n.angesehen === undefined).length,
        aktivitaet: Math.max(c.aktivitaet, k.angelegt),
        pausiert: pausiert(k),
        beendet: c.beendet === true,
      });
    }
    return zeilen.sort((a, b) => b.aktivitaet - a.aktivitaet || a.kontakt.name.localeCompare(b.kontakt.name, "de"));
  }

  /** Removes the local chat (contact deleted). */
  async chatLoeschen(gruppe: string): Promise<void> {
    this.chats.delete(gruppe);
    await this.u.ablage.entfernen(CHAT(gruppe));
  }

  private async kontakt(gruppe: string): Promise<Kontakt> {
    const k = await this.u.kontakte.zuGruppe(gruppe);
    if (!k) throw new Error("Kontakt nicht gefunden");
    return k;
  }

  /** Queues a text message and tries to send it. */
  async senden(gruppe: string, text: string): Promise<Nachricht> {
    const t = text.replace(/\s+$/u, "");
    if (!t.trim()) throw new Error("Leere Nachricht");
    if (t.length > MAX_TEXT) throw new Error(`Höchstens ${MAX_TEXT} Zeichen.`);
    const n = await this.reihe(async () => {
      const c = await this.chat(gruppe);
      const jetzt = this.jetzt();
      const n: Nachricht = {
        id: b64(zufall(16)),
        eigen: true,
        text: t,
        zeit: jetzt,
        empfangen: jetzt,
        angesehen: jetzt,
        zustand: "wird_gesendet",
      };
      c.nachrichten.push(n);
      c.aktivitaet = jetzt;
      await this.sichern(c);
      return n;
    });
    await this.ausgang(gruppe).catch(() => undefined);
    return n;
  }

  /**
   * Sends queued own messages of a chat in order (offline queue). On failure the queue stays
   * („wird gesendet“) and is retried with backoff, and on every reconnect (`Konto`).
   */
  ausgang(gruppe: string): Promise<void> {
    clearTimeout(this.wiederholung.get(gruppe)?.timer);
    return this.reihe(() => this.ausgangJetzt(gruppe)).then(
      () => {
        this.wiederholung.delete(gruppe);
      },
      (e: unknown) => {
        if (!this.gesperrt && !(e instanceof ApiFehler && e.code === "nicht_gefunden")) {
          const versuch = (this.wiederholung.get(gruppe)?.versuch ?? 0) + 1;
          const timer = setTimeout(() => void this.ausgang(gruppe).catch(() => undefined), wartezeit(versuch));
          this.wiederholung.set(gruppe, { versuch, timer });
        }
        throw e;
      },
    );
  }

  protected async ausgangJetzt(gruppe: string): Promise<void> {
    const c = await this.chat(gruppe);
    if (c.beendet || (!c.nachrichten.some((n) => n.zustand === "wird_gesendet") && !c.steuerAusgang?.length)) {
      return;
    }
    // Process everything pending first, so we encrypt in the newest epoch; a commit with an
    // unknown outcome must be settled before new messages can be encrypted.
    if (c.offenerCommit && (await this.pflegenJetzt(gruppe)) === "offen") {
      throw new ApiFehler("netzwerk", 0);
    }
    await this.abholenJetzt(gruppe);
    while (c.steuerAusgang?.length) {
      const k = await this.kontakt(gruppe);
      if (pausiert(k)) return;
      await this.einwerfenInhalt(c, k, c.steuerAusgang[0]!);
      c.steuerAusgang = c.steuerAusgang.slice(1);
      await this.sichern(c);
    }
    for (const n of c.nachrichten) {
      if (n.zustand !== "wird_gesendet") continue;
      const k = await this.kontakt(gruppe);
      if (pausiert(k)) return;
      await this.einwerfen(c, k, n);
    }
    // Update policy (7 days / 100 own messages); failures are retried on the next occasion.
    if (updateFaellig(c.update ?? updateErfolgt(0), this.jetzt())) {
      await this.pflegenJetzt(gruppe).catch(() => undefined);
    }
  }

  /** Encrypts and deposits one queued message; re-encrypts after catching up on commits. */
  private async einwerfen(c: Chat, k: Kontakt, n: Nachricht): Promise<void> {
    const a = await this.einwerfenInhalt(c, k, { v: 1, art: "text", id: n.id, zeit: n.zeit, text: n.text });
    n.zustand = "gesendet";
    n.seq = a;
    await this.sichern(c);
  }

  /** Encrypt → deposit; returns the seq. `epoche_veraltet`: process commits, encrypt again. */
  protected async einwerfenInhalt(c: Chat, k: Kontakt, inhalt: Inhalt): Promise<number> {
    const { k: kern } = this.u;
    const g = ausB64(c.gruppe);
    const relais = await this.u.relais();
    for (let versuch = 0; ; versuch++) {
      const daten = await kern.rufen("senden", g, inhaltKodieren(inhalt));
      const epoche = await kern.rufen("epoche", g);
      const erwartet = (await kern.rufen("mitglieder", g)).length;
      await this.u.speichern();
      try {
        const a = await relais.anfrage("einwerfen", { ...ziel(k), epoche, commit: false, erwartet, daten: b64(daten) });
        const seq = Number(a.seq);
        c.eigeneSeqs = [...c.eigeneSeqs, seq].slice(-MAX_EIGENE_SEQS);
        c.update = { ...(c.update ?? updateErfolgt(this.jetzt())), nachrichten: (c.update?.nachrichten ?? 0) + 1 };
        return seq;
      } catch (e) {
        if (e instanceof ApiFehler && e.code === "nicht_gefunden") {
          c.beendet = true;
          await this.sichern(c);
        }
        if (e instanceof ApiFehler && e.code === "epoche_veraltet" && versuch < 3) {
          await this.abholenJetzt(c.gruppe);
          k = await this.kontakt(c.gruppe);
          continue;
        }
        throw e;
      }
    }
  }

  /** Sends an Update commit if the policy says so (or resolves a pending one). */
  pflegen(gruppe: string): Promise<"bestaetigt" | "verloren" | "offen" | "nicht_faellig"> {
    return this.reihe(() => this.pflegenJetzt(gruppe));
  }

  protected async pflegenJetzt(gruppe: string): Promise<"bestaetigt" | "verloren" | "offen" | "nicht_faellig"> {
    const c = await this.chat(gruppe);
    if (c.beendet) return "nicht_faellig";
    const k0 = await this.kontakt(gruppe);
    if (pausiert(k0)) return "nicht_faellig";
    // Catch up first: commits of others, or our own pending commit coming back.
    await this.abholenJetzt(gruppe);
    if (c.beendet) return "nicht_faellig";
    if (!c.offenerCommit && !updateFaellig(c.update ?? updateErfolgt(0), this.jetzt())) return "nicht_faellig";
    const { k: kern } = this.u;
    const g = ausB64(gruppe);
    if (!c.offenerCommit) {
      const a = await kern.rufen("aktualisieren", g);
      c.offenerCommit = { daten: b64(a.commit), epoche: a.epoche, neuerToken: b64(a.neuerToken) };
      await this.u.speichern();
      await this.sichern(c);
    }
    const o = c.offenerCommit;
    const k = await this.kontakt(gruppe);
    const relais = await this.u.relais();
    const erwartet = (await kern.rufen("mitglieder", g)).length;
    try {
      const a = await relais.anfrage("einwerfen", {
        ...ziel(k),
        epoche: o.epoche,
        commit: true,
        erwartet,
        neuer_token: o.neuerToken,
        daten: o.daten,
      });
      c.eigeneSeqs = [...c.eigeneSeqs, Number(a.seq)].slice(-MAX_EIGENE_SEQS);
      await this.commitBestaetigt(c);
      await this.sichern(c);
      return "bestaetigt";
    } catch (e) {
      if (e instanceof ApiFehler && e.code === "epoche_veraltet") {
        // Lost the race: drop ours, process the winner, try again later.
        await kern.rufen("verworfen", g);
        c.offenerCommit = undefined;
        await this.u.speichern();
        await this.sichern(c);
        await this.abholenJetzt(gruppe);
        return "verloren";
      }
      if (e instanceof ApiFehler && e.code === "nicht_gefunden") {
        c.beendet = true;
        await this.sichern(c);
        return "nicht_faellig";
      }
      // Unknown outcome: keep it pending (resolved on the next fetch or deposited again).
      return "offen";
    }
  }

  /** Merge after the server's ack; the mailbox token moves to the new epoch. */
  private async commitBestaetigt(c: Chat): Promise<void> {
    await this.u.k.rufen("bestaetigt", ausB64(c.gruppe));
    c.offenerCommit = undefined;
    c.update = updateErfolgt(this.jetzt());
    await this.nachCommit(c, false);
    await this.u.speichern();
  }

  /** Fetches and processes everything new in a chat's group mailbox. */
  abholen(gruppe: string): Promise<void> {
    return this.reihe(() => this.abholenJetzt(gruppe));
  }

  protected async abholenJetzt(gruppe: string): Promise<void> {
    const c = await this.chat(gruppe);
    if (c.beendet) return;
    const relais = await this.u.relais();
    for (;;) {
      const k = await this.kontakt(gruppe);
      let a: { eintraege: { seq: number; daten: string; commit?: boolean }[]; mehr: boolean; zugestellt_bis?: number };
      try {
        a = (await relais.anfrage("abholen", { ...ziel(k), leser: c.leser })) as typeof a;
        this.abonniert.add(gruppe);
      } catch (e) {
        if (e instanceof ApiFehler && e.code === "nicht_gefunden") {
          c.beendet = true;
          await this.sichern(c);
          return;
        }
        throw e;
      }
      let geaendert = false;
      for (const e of a.eintraege) {
        if (c.eigeneSeqs.includes(e.seq)) continue;
        if (c.offenerCommit && e.commit && e.daten === c.offenerCommit.daten) {
          // Our own commit whose answer was lost: it won.
          await this.commitBestaetigt(c);
          geaendert = true;
          continue;
        }
        if (await this.verarbeiten(c, ausB64(e.daten))) geaendert = true;
      }
      if (typeof a.zugestellt_bis === "number") {
        for (const n of c.nachrichten) {
          if (n.zustand === "gesendet" && n.seq !== undefined && n.seq <= a.zugestellt_bis) {
            n.zustand = "zugestellt";
            geaendert = true;
          }
        }
      }
      const letzte = a.eintraege.at(-1);
      if (letzte) {
        // Kern state and chat first, then the ack: an acked item is never lost.
        await this.u.speichern();
        await this.sichern(c);
        await relais.anfrage("quittieren", { ...ziel(await this.kontakt(gruppe)), leser: c.leser, bis: letzte.seq });
      } else if (geaendert) {
        await this.sichern(c);
      }
      if (!a.mehr || !letzte) return;
    }
  }

  /** One group item; true if the chat changed. Undecryptable or foreign items are dropped. */
  protected async verarbeiten(c: Chat, daten: Uint8Array): Promise<boolean> {
    const { k: kern } = this.u;
    const g = ausB64(c.gruppe);
    let r;
    try {
      r = await kern.rufen("empfangen", g, daten);
    } catch {
      return false;
    }
    if (r.art === "vorschlag") return false;
    if (r.art === "commit") {
      // A foreign commit discards an own pending one (kern).
      c.offenerCommit = undefined;
      await this.nachCommit(c, r.entfernt);
      return true;
    }
    const k = await this.kontakt(c.gruppe);
    const mitglieder = await kern.rufen("mitglieder", g);
    const m = mitglieder.find((x) => x.index === r.absender);
    if (!m) return false;
    const eigen = gleich(m.identitaet, await kern.rufen("identitaet"));
    if (!eigen) {
      const geraet = k.geraete.find((x) => x.id === b64(m.geraetId));
      if (b64(m.identitaet) !== k.identitaet || !geraet || geraet.schluessel !== b64(m.geraetSchluessel)) {
        return false;
      }
    }
    const inhalt = inhaltLesen(r.daten);
    if (!inhalt) return false;
    return this.inhaltAnwenden(c, inhalt, eigen);
  }

  protected inhaltAnwenden(c: Chat, i: Inhalt, eigen: boolean): boolean {
    if (i.art === "regel") return regelUebernehmen(c, { regel: i.regel, zeit: i.zeit, id: i.id });
    if (c.nachrichten.some((n) => n.id === i.id)) return false;
    const jetzt = this.jetzt();
    const n: Nachricht = { id: i.id, eigen, text: i.text, zeit: i.zeit, empfangen: jetzt };
    if (eigen) {
      n.zustand = "gesendet";
      n.angesehen = jetzt;
    }
    c.nachrichten.push(n);
    c.nachrichten.sort((a, b) => a.zeit - b.zeit);
    c.aktivitaet = Math.max(c.aktivitaet, jetzt);
    return true;
  }

  /** After a merged commit: new epoch token, key-change check, removal. */
  protected async nachCommit(c: Chat, entfernt: boolean): Promise<void> {
    if (entfernt) {
      c.beendet = true;
      return;
    }
    const p = await this.u.k.rufen("postfach", ausB64(c.gruppe));
    const k = await this.u.kontakte.aendern(c.gruppe, (k) => ({
      ...k,
      postfach: { id: k.postfach.id, token: b64(p.token), epoche: p.epoche },
    }));
    await schluesselPruefen(this.u.k, this.u.kontakte, k);
  }
}
