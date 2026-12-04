// Receive side of messaging and the shared chat state (base of `Nachrichten`).
// `abholen` from the reader cursor (per-group random `leser` id) → MLS decrypt → the sender leaf
// must be one of the contact's known devices (same account identity and leaf key) or one of this
// account's own devices; anything else is dropped → store → `quittieren`. The kern state is saved
// before an ack, so an acked item is never lost.
import { ApiFehler } from "./api";
import { ausB64, b64, zufall } from "./bytes";
import { gleich } from "./beziehung";
import type { Relais } from "./beziehung";
import type { KernZugriff } from "./konto";
import type { JsonAblage, Kontakt, Kontakte } from "./kontakte";
import { schluesselPruefen } from "./schluesselwechsel";
import type { Regel } from "./selbstloeschen";
import { updateErfolgt } from "./epochen";
import { CHAT, inhaltLesen, regelUebernehmen, ziel, type Chat, type Inhalt, type Nachricht } from "./inhalt";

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

  protected async kontakt(gruppe: string): Promise<Kontakt> {
    const k = await this.u.kontakte.zuGruppe(gruppe);
    if (!k) throw new Error("Kontakt nicht gefunden");
    return k;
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

  /** Merge after the server's ack; the mailbox token moves to the new epoch. */
  protected async commitBestaetigt(c: Chat): Promise<void> {
    await this.u.k.rufen("bestaetigt", ausB64(c.gruppe));
    c.offenerCommit = undefined;
    c.update = updateErfolgt(this.jetzt());
    await this.nachCommit(c, false);
    await this.u.speichern();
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
