// Receive side of messaging and the shared chat state (base of `Nachrichten`).
// `abholen` from the reader cursor (per-group random `leser` id) → MLS decrypt → the sender leaf
// must be one of the contact's known devices (same account identity and leaf key) or one of this
// account's own devices; anything else is dropped → store → `quittieren`. The kern state is saved
// before an ack, so an acked item is never lost.
import { ApiFehler, type FremdesGeraet } from "./api";
import { ausB64, b64, zufall } from "./bytes";
import { gleich } from "./beziehung";
import type { Relais } from "./beziehung";
import type { KernZugriff } from "./konto";
import { pausiert, type Gruppenpostfach, type JsonAblage, type Kontakte } from "./kontakte";
import { schluesselPruefen } from "./schluesselwechsel";
import type { Regel } from "./selbstloeschen";
import { updateErfolgt } from "./epochen";
import { gruppennameSauber, mitgliederGruppieren, type Gruppen } from "./gruppenliste";
import {
  CHAT,
  DATEI,
  DATEI_ALT,
  inhaltLesen,
  regelUebernehmen,
  ziel,
  type Chat,
  type Inhalt,
  type Nachricht,
  type Teilnahme,
} from "./inhalt";

/** Sender of a group message: credential username and account identity (base64url). */
export interface Absender {
  name: string;
  identitaet: string;
}

export interface NachrichtenUmgebung {
  k: KernZugriff;
  relais: () => Promise<Relais>;
  kontakte: Kontakte;
  gruppen: Gruppen;
  ablage: JsonAblage & {
    entfernen(name: string): Promise<void>;
    /** Binary records (decrypted file cache). */
    schreiben(name: string, daten: Uint8Array): Promise<void>;
    lesen(name: string): Promise<Uint8Array | undefined>;
  };
  /** Saves the crypto state. */
  speichern: () => Promise<void>;
  jetzt?: () => number;
  /** Self-destruct default from the settings. */
  standardRegel?: () => Regel;
  /** Key directory (groups: key packages of new members) and blob store (files). */
  api?: {
    geraeteAbrufen(name: string): Promise<FremdesGeraet[]>;
    dateiHochladen(blob: Uint8Array<ArrayBuffer>, erwartet: number): Promise<string>;
    dateiLaden(ref: string, leser: string): Promise<Uint8Array<ArrayBuffer>>;
    dateiQuittieren(ref: string, leser: string): Promise<void>;
  };
  /** Own username (groups: own other devices). */
  eigenerName?: () => string;
  /** MLS device ids (base64url) of all devices of this account on the server (BA-09). */
  eigeneGeraete?: () => Promise<string[]>;
  /** Sync (BA-09): self-destruct default changed on another device. */
  einstellungUebernehmen?: (regel: Regel) => Promise<void>;
  /** Sync (BA-09): a contact request accepted on another device. */
  anfrageAnnehmen?: (gruppe: string) => Promise<unknown>;
  /** Sync (BA-09): contacts, groups or device names changed. */
  geaendert?: () => void;
}

export class Empfang {
  /** Fires `chat` (CustomEvent, detail = group id) when a chat changed. */
  readonly ereignisse = new EventTarget();
  protected chats = new Map<string, Chat>();
  private kette: Promise<unknown> = Promise.resolve();
  protected gesperrt = false;
  /** Group mailboxes fetched on the current connection (the server pushes `neu` for them). */
  readonly abonniert = new Set<string>();

  constructor(protected readonly u: NachrichtenUmgebung) {}

  jetzt(): number {
    return this.u.jetzt?.() ?? Date.now();
  }

  /** Runs `f` after all earlier operations (kern state and chat records stay consistent). */
  protected reihe<T>(f: () => Promise<T>): Promise<T> {
    const p = this.kette.catch(() => undefined).then(f);
    this.kette = p;
    return p;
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

  /** Deletes the local copies of the files of these messages. */
  protected async dateienEntfernen(gruppe: string, nachrichten: Nachricht[]): Promise<void> {
    for (const n of nachrichten) {
      if (!n.datei) continue;
      await this.u.ablage.entfernen(DATEI(gruppe, n.id));
      await this.u.ablage.entfernen(DATEI_ALT(n.id));
    }
  }

  /** Contact or group behind a group id (mailbox, paused state). */
  protected async teilnahme(gruppe: string): Promise<Teilnahme> {
    const k = await this.u.kontakte.zuGruppe(gruppe);
    if (k) return { postfach: k.postfach, pausiert: pausiert(k), kontakt: k };
    const g = await this.u.gruppen.zuGruppe(gruppe);
    if (g) return { postfach: g.postfach, pausiert: g.verlassen !== undefined, gruppe: g };
    throw new Error("Chat nicht gefunden");
  }

  /** Fetches and processes everything new in a chat's group mailbox. */
  abholen(gruppe: string): Promise<void> {
    return this.reihe(() => this.abholenJetzt(gruppe));
  }

  protected async abholenJetzt(gruppe: string): Promise<void> {
    const c = await this.chat(gruppe);
    if (c.beendet) return;
    await this.tokenAuffrischen(gruppe);
    const relais = await this.u.relais();
    for (;;) {
      const k = await this.teilnahme(gruppe);
      let a: {
        eintraege: { seq: number; daten: string; commit?: boolean; epoche?: number | null }[];
        mehr: boolean;
        zugestellt_bis?: number;
      };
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
        if (await this.verarbeiten(c, ausB64(e.daten), e.commit === true, e.epoche ?? undefined)) geaendert = true;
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
        // Ack with the fetch token: its epoch window covers exactly the items just read.
        await relais.anfrage("quittieren", { ...ziel(k), leser: c.leser, bis: letzte.seq });
      } else if (geaendert) {
        await this.sichern(c);
      }
      if (!a.mehr || !letzte) return;
    }
  }

  /**
   * One group item; true if the chat changed. Undecryptable or foreign items are dropped – except
   * a commit the server ordered for an epoch we have not passed yet: the server took its token, so
   * the chat is marked as disturbed (PB-01; the server cannot check MLS content).
   */
  protected async verarbeiten(c: Chat, daten: Uint8Array, istCommit: boolean, epoche?: number): Promise<boolean> {
    const { k: kern } = this.u;
    const g = ausB64(c.gruppe);
    let r;
    try {
      r = await kern.rufen("empfangen", g, daten, istCommit);
    } catch {
      // A commit of an epoch already passed is a re-delivery (lost ack), not an attack.
      if (!istCommit || c.gestoert || (epoche !== undefined && (await kern.rufen("epoche", g)) > epoche)) return false;
      c.gestoert = true;
      return true;
    }
    if (r.art === "vorschlag") {
      // Group leave: committed by another member after the fetch (gruppen.ts).
      c.vorschlaege = true;
      return false;
    }
    if (r.art === "commit") {
      // A foreign commit discards an own pending one (kern) and stored proposals.
      c.offenerCommit = undefined;
      c.vorschlaege = false;
      await this.nachCommit(c, r.entfernt);
      return true;
    }
    const t = await this.teilnahme(c.gruppe);
    const mitglieder = await kern.rufen("mitglieder", g);
    const m = mitglieder.find((x) => x.index === r.absender);
    if (!m) return false;
    const eigen = gleich(m.identitaet, await kern.rufen("identitaet"));
    const k = t.kontakt;
    if (!eigen && k) {
      const geraet = k.geraete.find((x) => x.id === b64(m.geraetId));
      if (b64(m.identitaet) !== k.identitaet || !geraet || geraet.schluessel !== b64(m.geraetSchluessel)) {
        return false;
      }
    }
    // Groups: every current member may send (the kern checked leaf and co-signature).
    const inhalt = inhaltLesen(r.daten);
    if (!inhalt) return false;
    const absender = t.gruppe && !eigen ? { name: m.benutzername, identitaet: b64(m.identitaet) } : undefined;
    return await this.inhaltAnwenden(c, inhalt, eigen, absender);
  }

  protected inhaltAnwenden(c: Chat, i: Inhalt, eigen: boolean, absender?: Absender): boolean | Promise<boolean> {
    if (i.art === "regel") return regelUebernehmen(c, { regel: i.regel, zeit: i.zeit, id: i.id }, this.jetzt());
    // Sync items count only inside the „Konto-Gruppe“ (kontogruppe.ts).
    if (i.art === "abgleich") return false;
    if (c.nachrichten.some((n) => n.id === i.id)) return false;
    const jetzt = this.jetzt();
    const n: Nachricht = { id: i.id, eigen, text: i.text, zeit: i.zeit, empfangen: jetzt };
    if (absender !== undefined) {
      n.absender = absender.name;
      n.absenderIdentitaet = absender.identitaet;
    }
    if (i.art === "datei") n.datei = i.datei;
    if (eigen) {
      n.zustand = "gesendet";
      n.angesehen = jetzt;
    }
    c.nachrichten.push(n);
    c.nachrichten.sort((a, b) => a.zeit - b.zeit);
    c.aktivitaet = Math.max(c.aktivitaet, jetzt);
    return true;
  }

  /** Merge after the server's ack; the mailbox token moves to the new epoch. */
  protected async commitBestaetigt(c: Chat): Promise<void> {
    const g = ausB64(c.gruppe);
    const offen = c.offenerCommit;
    try {
      await this.u.k.rufen("bestaetigt", g);
    } catch (e) {
      // The kern has no pending commit (its state and the chat record diverged, PA-02): resync.
      // Already past the commit's epoch → it was merged; else the group moved on without us.
      if (!offen) throw e;
      c.offenerCommit = undefined;
      if ((await this.u.k.rufen("epoche", g)) <= offen.epoche) c.gestoert = true;
      else await this.nachCommit(c, false);
      await this.u.speichern();
      await this.sichern(c);
      return;
    }
    const umschlaege = c.offenerCommit?.umschlaege ?? [];
    c.offenerCommit = undefined;
    c.update = updateErfolgt(this.jetzt());
    if (umschlaege.length) c.welcomeAusgang = [...(c.welcomeAusgang ?? []), ...umschlaege];
    await this.nachCommit(c, false);
    await this.u.speichern();
    await this.sichern(c);
    await this.welcomesSenden(c).catch(() => undefined);
  }

  /** Delivers Welcome envelopes of acked commits to the device inboxes (retried on failure). */
  protected async welcomesSenden(c: Chat): Promise<void> {
    if (!c.welcomeAusgang?.length) return;
    const relais = await this.u.relais();
    while (c.welcomeAusgang?.length) {
      const u = c.welcomeAusgang[0]!;
      await relais.anfrage("einwerfen", { ziel: "geraet", postfach: u.postfach, daten: u.daten });
      c.welcomeAusgang = c.welcomeAusgang.slice(1);
      await this.sichern(c);
    }
  }

  /**
   * Self-heal: the kern is ahead of the stored token (a merge whose bookkeeping was lost). A
   * replaced token reaches no newer epochs, so the current one is derived again.
   */
  private async tokenAuffrischen(gruppe: string): Promise<void> {
    const t = await this.teilnahme(gruppe);
    const g = ausB64(gruppe);
    if ((await this.u.k.rufen("epoche", g)) <= t.postfach.epoche) return;
    const p = await this.u.k.rufen("postfach", g);
    await this.postfachSetzen(t, { id: t.postfach.id, token: b64(p.token), epoche: p.epoche });
  }

  /** Stores the mailbox token of a new epoch with the chat's contact or group record. */
  protected async postfachSetzen(t: Teilnahme, postfach: Gruppenpostfach): Promise<void> {
    if (t.kontakt) await this.u.kontakte.aendern(t.kontakt.gruppe, (k) => ({ ...k, postfach }));
    else if (t.gruppe) await this.u.gruppen.aendern(t.gruppe.gruppe, (e) => ({ ...e, postfach }));
  }

  /** After a merged commit: new epoch token, key-change check / group refresh, removal. */
  protected async nachCommit(c: Chat, entfernt: boolean): Promise<void> {
    if (entfernt) {
      c.beendet = true;
      return;
    }
    const g = ausB64(c.gruppe);
    const p = await this.u.k.rufen("postfach", g);
    if (await this.u.gruppen.zuGruppe(c.gruppe)) {
      const selbst = await this.u.k.rufen("identitaet");
      const mitglieder = mitgliederGruppieren(await this.u.k.rufen("mitglieder", g), selbst);
      const name = gruppennameSauber(await this.u.k.rufen("gruppenname", g)) ?? "";
      await this.u.gruppen.aendern(c.gruppe, (e) => ({
        ...e,
        name: name || e.name,
        mitglieder,
        admin: mitglieder.some((m) => m.eigen && m.admin),
        postfach: { id: e.postfach.id, token: b64(p.token), epoche: p.epoche },
      }));
      return;
    }
    const k = await this.u.kontakte.aendern(c.gruppe, (k) => ({
      ...k,
      postfach: { id: k.postfach.id, token: b64(p.token), epoche: p.epoche },
    }));
    await schluesselPruefen(this.u.k, this.u.kontakte, k);
  }
}
