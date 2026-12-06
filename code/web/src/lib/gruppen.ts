// Real groups (R-06, D-15): native MLS groups of up to 50 accounts with one group mailbox.
// - Create: kern group with name + this account as admin in a group-context extension, Add of
//   every device of the chosen contacts (and own other devices), merged at once (no mailbox yet),
//   `gruppe_anlegen`, Welcome in an envelope (frame `gruppe`, secret = mailbox id) per device inbox.
// - Add / remove / rename / admins: one commit each, deposited like an Update (server orders;
//   `epoche_veraltet` → process the winner, retry); Welcomes leave only after the ack.
// - Leave: Remove proposals for all own leaves; any other member commits them after the fetch.
// The kern enforces the admin policy on every commit (gruppeninfo.rs), the UI only mirrors it.
import { ApiFehler, type FremdesGeraet } from "./api";
import { ausB64, b64 } from "./bytes";
import { rahmenKodieren } from "./beziehung";
import { pausiert, type Kontakt } from "./kontakte";
import {
  MAX_GRUPPENNAME,
  MAX_MITGLIEDER,
  mitgliederGruppieren,
  type Gruppeneintrag,
  type Gruppenmitglied,
} from "./gruppenliste";
import { Senden } from "./senden";
import { CHAT, MAX_EIGENE_SEQS, ziel, type Chat } from "./inhalt";
import type { Ausgang } from "../kern/typen";

export * from "./gruppenliste";

/** A device to invite: inbox address, inbox-key certificate and the account identity. */
interface Empfaenger {
  ausweis: Uint8Array;
  postfach: Uint8Array;
  identitaet: Uint8Array;
}

/** Errors shown to the user (German). */
export class GruppenFehler extends Error {
  override name = "GruppenFehler";
}

/** Trimmed group name, or a German error. */
export function gruppennamePruefen(name: string): string {
  const n = name.trim().replace(/\s+/gu, " ");
  if (!n) throw new GruppenFehler("Bitte gib einen Gruppennamen ein.");
  if ([...n].length > MAX_GRUPPENNAME) throw new GruppenFehler(`Höchstens ${MAX_GRUPPENNAME} Zeichen.`);
  return n;
}

const WIEDERHOLUNGEN = 4;

export class Gruppenverwaltung extends Senden {
  /** Groups whose stored proposals are being committed (no re-entry from the fetch). */
  private festschreibend = new Set<string>();

  private api() {
    const a = this.u.api;
    if (!a) throw new Error("kein Schlüsselverzeichnis");
    return a;
  }

  /** Key packages of every device of `name`, checked against the expected account identity. */
  private async geraeteHolen(
    name: string,
    identitaet?: string,
  ): Promise<{ pakete: Uint8Array[]; empfaenger: Empfaenger[] }> {
    let geraete: FremdesGeraet[];
    try {
      geraete = await this.api().geraeteAbrufen(name);
    } catch (e) {
      if (e instanceof ApiFehler && e.code === "nicht_gefunden") return { pakete: [], empfaenger: [] };
      throw e;
    }
    const pakete: Uint8Array[] = [];
    const empfaenger: Empfaenger[] = [];
    for (const g of geraete) {
      const info = await this.u.k.rufen("paketInfo", g.schluesselpaket);
      // The server must not swap keys: every package belongs to the known account.
      if (info.benutzername !== name || (identitaet !== undefined && b64(info.identitaet) !== identitaet)) {
        throw new GruppenFehler(`Die Schlüssel von ${name} passen nicht zum Kontakt.`);
      }
      identitaet ??= b64(info.identitaet);
      pakete.push(g.schluesselpaket);
      empfaenger.push({ ausweis: g.ausweis, postfach: g.postfach, identitaet: info.identitaet });
    }
    return { pakete, empfaenger };
  }

  /** Devices of the given contacts plus this account's other devices. */
  private async geraeteSammeln(
    kontakte: Kontakt[],
    eigene: boolean,
  ): Promise<{ pakete: Uint8Array[]; empfaenger: Empfaenger[] }> {
    const pakete: Uint8Array[] = [];
    const empfaenger: Empfaenger[] = [];
    for (const k of kontakte) {
      const g = await this.geraeteHolen(k.name, k.identitaet);
      if (!g.pakete.length) throw new GruppenFehler(`${k.name} hat gerade kein erreichbares Gerät.`);
      pakete.push(...g.pakete);
      empfaenger.push(...g.empfaenger);
    }
    const name = this.u.eigenerName?.();
    if (eigene && name) {
      const selbst = b64(await this.u.k.rufen("identitaet"));
      const g = await this.geraeteHolen(name, selbst);
      pakete.push(...g.pakete);
      empfaenger.push(...g.empfaenger);
    }
    return { pakete, empfaenger };
  }

  /** Welcome envelopes (frame `gruppe`, secret = mailbox id), one per device inbox. */
  private async einladungen(
    empfaenger: Empfaenger[],
    welcome: Uint8Array | null,
    postfachId: Uint8Array,
  ): Promise<{ postfach: string; daten: string }[]> {
    if (!welcome) throw new Error("kein Welcome");
    const rahmen = rahmenKodieren({ weg: "gruppe", geheimnis: postfachId, welcome });
    const aus = [];
    for (const e of empfaenger) {
      const daten = await this.u.k.rufen("verschliessen", e.ausweis, e.identitaet, 1, rahmen);
      aus.push({ postfach: b64(e.postfach), daten: b64(daten) });
    }
    return aus;
  }

  private kontakteGueltig(kontakte: Kontakt[]): void {
    const p = kontakte.find((k) => pausiert(k));
    if (p) throw new GruppenFehler(`Bestätige zuerst die neuen Schlüssel von ${p.name}.`);
  }

  /** Creates a group with the chosen contacts; this account is its admin. */
  async gruppeAnlegen(name: string, kontakte: Kontakt[]): Promise<Gruppeneintrag> {
    const n = gruppennamePruefen(name);
    if (!kontakte.length) throw new GruppenFehler("Wähle mindestens einen Kontakt aus.");
    if (kontakte.length + 1 > MAX_MITGLIEDER) {
      throw new GruppenFehler(`Eine Gruppe hat höchstens ${MAX_MITGLIEDER} Mitglieder.`);
    }
    this.kontakteGueltig(kontakte);
    return this.reihe(async () => {
      const { k } = this.u;
      const { pakete, empfaenger } = await this.geraeteSammeln(kontakte, true);
      const g = await k.rufen("gruppeErstellenMitName", n);
      try {
        const a = await k.rufen("hinzufuegen", g, pakete);
        // No mailbox exists yet, so nobody can race this commit: merge it right away.
        await k.rufen("bestaetigt", g);
        const p = await k.rufen("postfach", g);
        const relais = await this.u.relais();
        await relais.anfrage("gruppe_anlegen", { postfach: b64(p.id), token: b64(p.token), epoche: p.epoche });
        const umschlaege = await this.einladungen(empfaenger, a.welcome, p.id);
        const mitglieder = mitgliederGruppieren(await k.rufen("mitglieder", g), await k.rufen("identitaet"));
        const jetzt = this.jetzt();
        const e = await this.u.gruppen.speichern({
          gruppe: b64(g),
          name: n,
          postfach: { id: b64(p.id), token: b64(p.token), epoche: p.epoche },
          mitglieder,
          admin: true,
          angelegt: jetzt,
        });
        const c = await this.chat(e.gruppe);
        c.welcomeAusgang = umschlaege;
        c.aktivitaet = jetzt;
        await this.u.speichern();
        await this.sichern(c);
        await this.welcomesSenden(c).catch(() => undefined);
        return e;
      } catch (err) {
        await k.rufen("gruppeLoeschen", g).catch(() => undefined);
        await this.u.speichern().catch(() => undefined);
        throw err;
      }
    });
  }

  private async eintrag(gruppe: string): Promise<Gruppeneintrag> {
    const e = await this.u.gruppen.zuGruppe(gruppe);
    if (!e) throw new GruppenFehler("Gruppe nicht gefunden.");
    return e;
  }

  /**
   * One membership commit: catch up, settle a pending commit, create ours, deposit; on a lost
   * race the winner is processed and the change is built again (the admin check runs anew).
   */
  private verwalten(gruppe: string, erzeugen: (e: Gruppeneintrag, c: Chat) => ReturnType<CommitErzeuger>) {
    return this.reihe(async () => {
      const c = await this.chat(gruppe);
      for (let versuch = 0; versuch < WIEDERHOLUNGEN; versuch++) {
        await this.abholenJetzt(gruppe);
        if (c.beendet) throw new GruppenFehler("Du bist nicht mehr Mitglied dieser Gruppe.");
        if (c.gestoert) throw new GruppenFehler("Diese Gruppe ist gestört. Lege eine neue Gruppe an.");
        if (c.offenerCommit) {
          if ((await this.commitJetzt(c)) === "offen") throw new ApiFehler("netzwerk", 0);
          continue;
        }
        const e = await this.eintrag(gruppe);
        if (e.verlassen) throw new GruppenFehler("Du verlässt diese Gruppe gerade.");
        const r = await this.commitJetzt(c, () => erzeugen(e, c));
        if (r === "bestaetigt" || r === "nicht_faellig") return;
        if (r === "offen") throw new ApiFehler("netzwerk", 0);
      }
      throw new GruppenFehler("Die Gruppe wurde gerade gleichzeitig geändert. Bitte versuche es noch einmal.");
    });
  }

  private adminPruefen(e: Gruppeneintrag): void {
    if (!e.admin) throw new GruppenFehler("Nur Admins können das ändern.");
  }

  /** Adds contacts (admins only). */
  async mitgliederHinzufuegen(gruppe: string, kontakte: Kontakt[]): Promise<void> {
    if (!kontakte.length) return;
    this.kontakteGueltig(kontakte);
    await this.verwalten(gruppe, async (e) => {
      this.adminPruefen(e);
      const neu = kontakte.filter((k) => !e.mitglieder.some((m) => m.identitaet === k.identitaet));
      if (!neu.length) throw new GruppenFehler("Diese Kontakte sind schon in der Gruppe.");
      if (e.mitglieder.length + neu.length > MAX_MITGLIEDER) {
        throw new GruppenFehler(`Eine Gruppe hat höchstens ${MAX_MITGLIEDER} Mitglieder.`);
      }
      const { pakete, empfaenger } = await this.geraeteSammeln(neu, false);
      const ausgang = await this.u.k.rufen("hinzufuegen", ausB64(gruppe), pakete);
      return { ausgang, umschlaege: await this.einladungen(empfaenger, ausgang.welcome, ausB64(e.postfach.id)) };
    });
  }

  /** Removes an account with all its devices (admins only). */
  async mitgliedEntfernen(gruppe: string, identitaet: string): Promise<void> {
    await this.verwalten(gruppe, async (e) => {
      this.adminPruefen(e);
      const m = this.mitglied(e, identitaet);
      if (m.eigen) throw new GruppenFehler("Zum Austreten „Gruppe verlassen“ verwenden.");
      return { ausgang: await this.u.k.rufen("entfernen", ausB64(gruppe), m.leaves) };
    });
  }

  /** Renames the group (admins only). */
  async umbenennen(gruppe: string, name: string): Promise<void> {
    const n = gruppennamePruefen(name);
    await this.verwalten(gruppe, async (e) => {
      this.adminPruefen(e);
      return { ausgang: await this.infoSetzen(gruppe, n, e.mitglieder.filter((m) => m.admin)) };
    });
  }

  /** Grants or revokes the admin role of a member (admins only; at least one admin stays). */
  async adminSetzen(gruppe: string, identitaet: string, admin: boolean): Promise<void> {
    await this.verwalten(gruppe, async (e) => {
      this.adminPruefen(e);
      this.mitglied(e, identitaet);
      const admins = e.mitglieder.filter((m) => (m.identitaet === identitaet ? admin : m.admin));
      if (!admins.length) throw new GruppenFehler("Eine Gruppe braucht mindestens einen Admin.");
      return { ausgang: await this.infoSetzen(gruppe, e.name, admins) };
    });
  }

  private infoSetzen(gruppe: string, name: string, admins: Gruppenmitglied[]): Promise<Ausgang> {
    return this.u.k.rufen("infoSetzen", ausB64(gruppe), name, admins.flatMap((m) => m.leaves));
  }

  private mitglied(e: Gruppeneintrag, identitaet: string): Gruppenmitglied {
    const m = e.mitglieder.find((x) => x.identitaet === identitaet);
    if (!m) throw new GruppenFehler("Dieses Mitglied ist nicht in der Gruppe.");
    return m;
  }

  /**
   * Leaves the group: Remove proposals for all own devices; another member commits them. The
   * last admin has to appoint another admin first. Alone in the group: the mailbox is deleted.
   */
  async verlassen(gruppe: string): Promise<void> {
    await this.reihe(async () => {
      const c = await this.chat(gruppe);
      await this.abholenJetzt(gruppe).catch(() => undefined);
      if (c.beendet) return;
      const e = await this.eintrag(gruppe);
      const andere = e.mitglieder.filter((m) => !m.eigen);
      if (!andere.length) {
        const relais = await this.u.relais();
        await relais.anfrage("gruppe_loeschen", { ...ziel(e) }).catch((x: unknown) => {
          if (!(x instanceof ApiFehler && x.code === "nicht_gefunden")) throw x;
        });
        c.beendet = true;
        await this.sichern(c);
        return;
      }
      if (e.admin && !andere.some((m) => m.admin)) {
        throw new GruppenFehler("Ernenne zuerst ein anderes Mitglied zum Admin.");
      }
      await this.austrittVorschlagen(c, e);
    });
  }

  /** Deposits the leave proposals of the current epoch and remembers them. */
  private async austrittVorschlagen(c: Chat, e: Gruppeneintrag): Promise<void> {
    const { k } = this.u;
    const g = ausB64(c.gruppe);
    const vorschlaege = await k.rufen("verlassen", g);
    const epoche = await k.rufen("epoche", g);
    const erwartet = (await k.rufen("mitglieder", g)).length;
    await this.u.speichern();
    const relais = await this.u.relais();
    for (const v of vorschlaege) {
      const a = await relais.anfrage("einwerfen", { ...ziel(e), epoche, commit: false, erwartet, daten: b64(v) });
      c.eigeneSeqs = [...c.eigeneSeqs, Number(a.seq)].slice(-MAX_EIGENE_SEQS);
    }
    await this.u.gruppen.aendern(c.gruppe, (x) => ({ ...x, verlassen: { zeit: this.jetzt(), epoche } }));
    await this.sichern(c);
  }

  /**
   * After every fetch of a group: commit stored proposals of others (a leave), and repeat the
   * own leave proposals if another commit made them void.
   */
  protected override async abholenJetzt(gruppe: string): Promise<void> {
    await super.abholenJetzt(gruppe);
    if (this.festschreibend.has(gruppe)) return;
    const e = await this.u.gruppen.zuGruppe(gruppe);
    if (!e) return;
    const c = await this.chat(gruppe);
    if (c.beendet || c.gestoert) return;
    this.festschreibend.add(gruppe);
    try {
      if (e.verlassen) {
        if ((await this.u.k.rufen("epoche", ausB64(gruppe))) > e.verlassen.epoche) {
          await this.austrittVorschlagen(c, e);
        }
        return;
      }
      if (c.vorschlaege && !c.offenerCommit) {
        const r = await this.commitJetzt(c, async () => {
          const ausgang = await this.u.k.rufen("vorschlaegeFestschreiben", ausB64(gruppe));
          if (!ausgang) throw new Verzicht();
          return { ausgang };
        }).catch((x: unknown) => {
          if (x instanceof Verzicht) return "nicht_faellig" as const;
          throw x;
        });
        if (r === "bestaetigt" || r === "nicht_faellig") c.vorschlaege = false;
        await this.sichern(c);
      }
    } finally {
      this.festschreibend.delete(gruppe);
    }
  }

  /** Removes a group the user is no longer part of (local state only). */
  async gruppeEntfernen(gruppe: string): Promise<void> {
    await this.reihe(async () => {
      await this.u.k.rufen("gruppeLoeschen", ausB64(gruppe)).catch(() => undefined);
      await this.u.gruppen.entfernen(gruppe);
      await this.dateienEntfernen(gruppe, (await this.chat(gruppe)).nachrichten);
      this.chats.delete(gruppe);
      await this.u.ablage.entfernen(CHAT(gruppe));
      await this.u.speichern();
    });
  }
}

type CommitErzeuger = () => Promise<{ ausgang: Ausgang; umschlaege?: { postfach: string; daten: string }[] }>;

/** Nothing to commit (proposals already gone). */
class Verzicht extends Error {}
