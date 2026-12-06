// Own devices in the chats (BA-09, R-11), layered between group management and the messaging
// facade:
// - „Konto-Gruppe“: an MLS group whose leaves are only this account's devices, with its own
//   mailbox like any chat (hidden from the chat list). It carries the sync items of
//   abgleich.ts as content `art: "abgleich"`; only items from own leaves count.
// - Membership: every own device is a leaf of every chat. `geraeteAbgleichen` compares the
//   server's device list with the own leaves of each chat and commits Remove for devices that
//   are gone (removed device = removed leaf, cannot read the next epoch) and Add for devices
//   that are missing (newly linked device; Welcome frame `eigen`, secret = mailbox id). Both
//   are ordinary ordered commits, so concurrent runs on two devices converge.
// - Own-device Welcomes join only chats announced by an item (or the Konto-Gruppe named in the
//   linking package); others wait up to 4 days for their item.
import { ApiFehler } from "./api";
import { ausB64, b64, zufall } from "./bytes";
import { geraetVon, gleich, rahmenKodieren } from "./beziehung";
import type { Absender } from "./empfangen";
import { Gruppenverwaltung } from "./gruppen";
import { mitgliederGruppieren, MAX_MITGLIEDER } from "./gruppenliste";
import { CHAT, type Chat, type Inhalt, type Teilnahme } from "./inhalt";
import type { Gruppenpostfach, Kontakt } from "./kontakte";
import {
  einstellungenLesen,
  gruppenWertLesen,
  kontaktWert,
  kontaktWertLesen,
  leererStand,
  MAX_WARTEND,
  setzen,
  STAND,
  WARTEND_MS,
  zusammenfuehren,
  zustandUebernehmen,
  type Eintrag,
  type Kopplungsdaten,
  type Stand,
} from "./abgleich";

const WIEDERHOLUNGEN = 5;

export class Kontogruppe extends Gruppenverwaltung {
  private stand: Stand | undefined;
  private selbst: string | undefined;
  private geplant: ReturnType<typeof setTimeout> | undefined;

  /** Forgets the decrypted sync state (lock). */
  vergessen(): void {
    clearTimeout(this.geplant);
    this.stand = undefined;
    this.selbst = undefined;
  }

  async standLesen(): Promise<Stand> {
    this.stand ??= (await this.u.ablage.lesenJson<Stand>(STAND)) ?? leererStand();
    return this.stand;
  }

  private async standSichern(): Promise<void> {
    if (this.stand) await this.u.ablage.schreibenJson(STAND, this.stand);
  }

  /** Own MLS device id (base64url). */
  async geraetId(): Promise<string> {
    this.selbst ??= b64(await this.u.k.rufen("geraetId"));
    return this.selbst;
  }

  private async kontoGruppe(gruppe: string): Promise<Gruppenpostfach | undefined> {
    const kg = (await this.standLesen()).kontoGruppe;
    return kg?.gruppe === gruppe ? kg.postfach : undefined;
  }

  protected override async teilnahme(gruppe: string): Promise<Teilnahme> {
    const p = await this.kontoGruppe(gruppe);
    if (p) return { postfach: p, pausiert: false, konto: true };
    return super.teilnahme(gruppe);
  }

  protected override async postfachSetzen(t: Teilnahme, postfach: Gruppenpostfach): Promise<void> {
    if (!t.konto) return super.postfachSetzen(t, postfach);
    const kg = (await this.standLesen()).kontoGruppe;
    if (kg) kg.postfach = postfach;
    await this.standSichern();
  }

  protected override async nachCommit(c: Chat, entfernt: boolean): Promise<void> {
    if (!(await this.kontoGruppe(c.gruppe))) return super.nachCommit(c, entfernt);
    if (entfernt) {
      c.beendet = true;
      return;
    }
    const p = await this.u.k.rufen("postfach", ausB64(c.gruppe));
    const kg = (await this.standLesen()).kontoGruppe!;
    kg.postfach = { id: kg.postfachId, token: b64(p.token), epoche: p.epoche };
    await this.standSichern();
  }

  protected override async inhaltAnwenden(c: Chat, i: Inhalt, eigen: boolean, absender?: Absender): Promise<boolean> {
    if (!(await this.kontoGruppe(c.gruppe))) return super.inhaltAnwenden(c, i, eigen, absender);
    // Only own devices are leaves; anything else in this group is ignored.
    if (i.art === "abgleich" && eigen) await this.eintraegeAnwenden(i.eintraege);
    return false;
  }

  /** Group ids of every chat: contacts (1:1), groups and the Konto-Gruppe once joined. */
  async alleChats(): Promise<string[]> {
    const kg = (await this.standLesen()).kontoGruppe;
    return [
      ...(kg?.postfach ? [kg.gruppe] : []),
      ...(await this.u.kontakte.alle()).map((k) => k.gruppe),
      ...(await this.u.gruppen.alle()).map((g) => g.gruppe),
    ];
  }

  // ---- sync items ----

  /** Plans a sync run shortly after local changes (contacts, settings). */
  abgleichPlanen(): void {
    if (this.gesperrt) return;
    clearTimeout(this.geplant);
    this.geplant = setTimeout(() => void this.abgleichen().catch(() => undefined), 200);
  }

  /** Derives items from the local state and sends the changed ones to the other devices. */
  async abgleichen(): Promise<Eintrag[]> {
    const neu = await this.reihe(async () => (this.gesperrt ? [] : this.lokalErfassen()));
    if (neu.length) await this.kontoAusgang();
    return neu;
  }

  /** Stamps local changes not yet recorded as items and queues them (caller holds `reihe`). */
  private async lokalErfassen(): Promise<Eintrag[]> {
    const s = await this.standLesen();
    const g = await this.geraetId();
    const jetzt = this.jetzt();
    const neu: Eintrag[] = [];
    const satz = (schluessel: string, wert: unknown) => {
      const e = setzen(s, schluessel, wert, g, jetzt);
      if (e) neu.push(e);
    };
    for (const k of await this.u.kontakte.alle()) satz(`kontakt:${k.gruppe}`, kontaktWert(k));
    for (const e of await this.u.gruppen.alle()) {
      if (!e.verlassen) satz(`gruppe:${e.gruppe}`, { postfach: e.postfach.id, angelegt: e.angelegt });
    }
    const regel = this.u.standardRegel?.();
    if (regel) satz("einstellungen", { selbstloeschen: regel });
    if (neu.length) await this.versenden(neu);
    return neu;
  }

  /** Sets one item explicitly (deletion: `null`, device names) and sends it. */
  async eintragSetzen(schluessel: string, wert: unknown): Promise<void> {
    const neu = await this.reihe(async () => {
      const e = setzen(await this.standLesen(), schluessel, wert, await this.geraetId(), this.jetzt());
      if (e) await this.versenden([e]);
      return e !== undefined;
    });
    if (neu) await this.kontoAusgang();
  }

  /** Sends the Konto-Gruppe's queue; offline it stays queued for the next connect. */
  private async kontoAusgang(): Promise<void> {
    const kg = (await this.standLesen()).kontoGruppe;
    if (kg?.postfach) await this.ausgang(kg.gruppe).catch(() => undefined);
  }

  /** Stores the items and queues them for the Konto-Gruppe (sent now or after reconnect). */
  private async versenden(liste: Eintrag[]): Promise<void> {
    await this.standSichern();
    const kg = (await this.standLesen()).kontoGruppe;
    if (!kg?.postfach) return;
    const c = await this.chat(kg.gruppe);
    const zeit = this.jetzt();
    const id = b64(zufall(16));
    c.steuerAusgang = [...(c.steuerAusgang ?? []), { v: 1, art: "abgleich", id, zeit, eintraege: liste }];
    await this.sichern(c);
  }

  /** Merges received items (last writer wins) and applies the winners locally. */
  async eintraegeAnwenden(liste: unknown[], lokalZuerst = true): Promise<void> {
    // A local change made before this arrived must not lose against an older remote item
    // just because the planned sync run has not stamped it yet.
    if (lokalZuerst && (await this.lokalErfassen()).length) {
      void Promise.resolve().then(() => this.kontoAusgang());
    }
    const s = await this.standLesen();
    const gewonnen = zusammenfuehren(s, liste);
    for (const e of gewonnen) await this.anwenden(e).catch(() => undefined);
    await this.standSichern();
    if (gewonnen.length) await this.wartendeVerarbeiten();
    if (gewonnen.length) this.u.geaendert?.();
  }

  private async anwenden(e: Eintrag): Promise<void> {
    const [art, id] = [e.s.slice(0, e.s.indexOf(":")), e.s.slice(e.s.indexOf(":") + 1)];
    if (art === "kontakt") {
      const k = await this.u.kontakte.zuGruppe(id);
      if (e.w === null) {
        if (k) await this.kontaktLokalLoeschen(id);
        return;
      }
      const w = kontaktWertLesen(e.w);
      if (!w) return;
      // Accepted on another device while this one still shows the request.
      if (!k) await this.u.anfrageAnnehmen?.(id);
      const jetzt = k ?? (await this.u.kontakte.zuGruppe(id));
      if (!jetzt) return;
      const neu = zustandUebernehmen(jetzt, w);
      if (neu !== jetzt) await this.u.kontakte.speichern(neu);
      return;
    }
    if (e.s === "einstellungen") {
      const w = einstellungenLesen(e.w);
      if (w) await this.u.einstellungUebernehmen?.(w.selbstloeschen);
    }
  }

  /** Deletes a contact here after it was deleted on another device (mailbox already gone). */
  private async kontaktLokalLoeschen(gruppe: string): Promise<void> {
    await this.u.k.rufen("gruppeLoeschen", ausB64(gruppe)).catch(() => undefined);
    await this.u.kontakte.entfernen(gruppe);
    this.chats.delete(gruppe);
    await this.u.ablage.entfernen(CHAT(gruppe));
    await this.u.speichern();
  }

  // ---- own-device Welcomes ----

  /** Welcome from an own device (frame `eigen`): joins if announced, else waits for the item. */
  eigenesWelcome(postfachId: Uint8Array, welcome: Uint8Array): Promise<void> {
    return this.reihe(async () => {
      if (postfachId.length !== 32) return;
      const s = await this.standLesen();
      s.wartend = [...s.wartend, { postfach: b64(postfachId), welcome: b64(welcome), zeit: this.jetzt() }].slice(
        -MAX_WARTEND,
      );
      await this.standSichern();
      await this.wartendeVerarbeiten();
    });
  }

  private async wartendeVerarbeiten(): Promise<void> {
    const s = await this.standLesen();
    const jetzt = this.jetzt();
    const bleiben: Stand["wartend"] = [];
    let neu = false;
    for (const w of s.wartend) {
      const z = await this.zielVon(s, w.postfach);
      if (z === "unbekannt") {
        if (jetzt - w.zeit < WARTEND_MS) bleiben.push(w);
        continue;
      }
      if (z === "vorhanden") continue;
      if (await this.beitreten(s, z, w.postfach, ausB64(w.welcome)).catch(() => false)) neu = true;
    }
    s.wartend = bleiben;
    await this.standSichern();
    if (neu) this.u.geaendert?.();
  }

  /** What an own-device Welcome for this mailbox id is for. */
  private async zielVon(
    s: Stand,
    postfach: string,
  ): Promise<"unbekannt" | "vorhanden" | { art: "konto" | "kontakt" | "gruppe"; gruppe: string; eintrag?: Eintrag }> {
    const kg = s.kontoGruppe;
    if (kg?.postfachId === postfach) return kg.postfach ? "vorhanden" : { art: "konto", gruppe: kg.gruppe };
    for (const e of Object.values(s.eintraege)) {
      if (e.w === null) continue;
      const art = e.s.startsWith("kontakt:") ? "kontakt" : e.s.startsWith("gruppe:") ? "gruppe" : undefined;
      if (!art || (e.w as { postfach?: unknown }).postfach !== postfach) continue;
      const gruppe = e.s.slice(art.length + 1);
      const da = art === "kontakt" ? await this.u.kontakte.zuGruppe(gruppe) : await this.u.gruppen.zuGruppe(gruppe);
      return da ? "vorhanden" : { art, gruppe, eintrag: e };
    }
    return "unbekannt";
  }

  /** Joins and creates the local record; the group id must match the announced one. */
  private async beitreten(
    s: Stand,
    z: { art: "konto" | "kontakt" | "gruppe"; gruppe: string; eintrag?: Eintrag },
    postfach: string,
    welcome: Uint8Array,
  ): Promise<boolean> {
    const { k } = this.u;
    const g = await k.rufen("beitreten", welcome);
    const verwerfen = async () => {
      // Never drop the state of a chat this device already has.
      if (!(await this.bekannt(b64(g)))) await k.rufen("gruppeLoeschen", g).catch(() => undefined);
      await this.u.speichern();
      return false;
    };
    if (b64(g) !== z.gruppe) return verwerfen();
    const selbst = await k.rufen("identitaet");
    const mitglieder = await k.rufen("mitglieder", g);
    const p = await k.rufen("postfach", g);
    const pf = { id: postfach, token: b64(p.token), epoche: p.epoche };
    const jetzt = this.jetzt();
    if (z.art === "konto") {
      if (!mitglieder.every((m) => gleich(m.identitaet, selbst))) return verwerfen();
      s.kontoGruppe = { ...s.kontoGruppe!, postfach: pf };
      // Items this device wrote before it could reach the others (its own device name).
      const ich = await this.geraetId();
      const eigene = Object.values(s.eintraege).filter((e) => e.g === ich);
      if (eigene.length) {
        await this.u.speichern();
        await this.versenden(eigene);
        // Runs after the current queue step (never awaited inside it).
        void this.kontoAusgang();
      }
    } else if (z.art === "kontakt") {
      const w = kontaktWertLesen(z.eintrag?.w);
      const fremd = mitglieder.filter((m) => !gleich(m.identitaet, selbst));
      if (!w || !fremd.length || fremd.some((m) => b64(m.identitaet) !== w.identitaet || m.benutzername !== w.name)) {
        return verwerfen();
      }
      const kontakt: Kontakt = {
        name: w.name,
        identitaet: w.identitaet,
        zustand: w.zustand,
        gruppe: z.gruppe,
        postfach: pf,
        geraete: fremd.map(geraetVon),
        weg: w.weg,
        angelegt: w.angelegt,
      };
      await this.u.kontakte.speichern(kontakt);
    } else {
      const w = gruppenWertLesen(z.eintrag?.w);
      const name = await k.rufen("gruppenname", g);
      const gm = mitgliederGruppieren(mitglieder, selbst);
      if (!w || !name || gm.length > MAX_MITGLIEDER) return verwerfen();
      await this.u.gruppen.speichern({
        gruppe: z.gruppe,
        name,
        postfach: pf,
        mitglieder: gm,
        admin: gm.some((m) => m.eigen && m.admin),
        angelegt: w.angelegt || jetzt,
      });
    }
    await this.u.speichern();
    await this.standSichern();
    return true;
  }

  private async bekannt(gruppe: string): Promise<boolean> {
    return (
      (await this.kontoGruppe(gruppe)) !== undefined ||
      (await this.u.kontakte.zuGruppe(gruppe)) !== undefined ||
      (await this.u.gruppen.zuGruppe(gruppe)) !== undefined
    );
  }

  // ---- linking ----

  /** Existing device: snapshot for the linking package (creates the Konto-Gruppe first). */
  async kopplungsdaten(ticket: Uint8Array): Promise<Kopplungsdaten> {
    const kontoGruppe = await this.kontoGruppeSicherstellen();
    await this.abgleichen();
    const s = await this.standLesen();
    return { v: 1, ticket: b64(ticket), kontoGruppe, eintraege: Object.values(s.eintraege) };
  }

  /** New device: takes over the snapshot (before anything else writes sync items). */
  kopplungUebernehmen(d: Kopplungsdaten): Promise<void> {
    return this.reihe(async () => {
      const kg = d.kontoGruppe;
      if (typeof kg?.gruppe !== "string" || typeof kg.postfachId !== "string") throw new Error("Kopplungsdaten");
      this.stand = { ...leererStand(), kontoGruppe: { gruppe: kg.gruppe, postfachId: kg.postfachId } };
      await this.eintraegeAnwenden(Array.isArray(d.eintraege) ? d.eintraege : [], false);
    });
  }

  // ---- Konto-Gruppe and device membership ----

  /** Creates the Konto-Gruppe (first linked device); returns id and mailbox id. */
  kontoGruppeSicherstellen(): Promise<{ gruppe: string; postfachId: string }> {
    return this.reihe(async () => {
      const s = await this.standLesen();
      if (s.kontoGruppe?.postfach) return { gruppe: s.kontoGruppe.gruppe, postfachId: s.kontoGruppe.postfachId };
      const { k } = this.u;
      const g = await k.rufen("gruppeErstellen");
      try {
        const p = await k.rufen("postfach", g);
        const relais = await this.u.relais();
        await relais.anfrage("gruppe_anlegen", { postfach: b64(p.id), token: b64(p.token), epoche: p.epoche });
        s.kontoGruppe = {
          gruppe: b64(g),
          postfachId: b64(p.id),
          postfach: { id: b64(p.id), token: b64(p.token), epoche: p.epoche },
        };
      } catch (e) {
        await k.rufen("gruppeLoeschen", g).catch(() => undefined);
        throw e;
      }
      await this.u.speichern();
      await this.standSichern();
      return { gruppe: s.kontoGruppe.gruppe, postfachId: s.kontoGruppe.postfachId };
    });
  }

  /**
   * Brings every chat in line with the server's device list (MLS ids of all own devices incl.
   * this one): Remove for leaves of devices that are gone, Add for devices that are missing.
   * Returns the chats that still miss a device (its key packages are not there yet).
   */
  async geraeteAbgleichen(geraete?: string[]): Promise<string[]> {
    const ids = geraete ?? (await this.u.eigeneGeraete?.());
    if (!ids) return [];
    const offen: string[] = [];
    for (const gruppe of await this.alleChats()) {
      try {
        if (!(await this.mitgliedschaftAbgleichen(gruppe, new Set(ids)))) offen.push(gruppe);
      } catch {
        offen.push(gruppe);
      }
    }
    return offen;
  }

  /** One chat; true when its own leaves match `ids`. */
  private mitgliedschaftAbgleichen(gruppe: string, ids: Set<string>): Promise<boolean> {
    return this.reihe(async () => {
      const { k } = this.u;
      const c = await this.chat(gruppe);
      const g = ausB64(gruppe);
      for (let versuch = 0; versuch < WIEDERHOLUNGEN; versuch++) {
        await this.abholenJetzt(gruppe);
        if (c.beendet || c.gestoert) return true;
        if (c.offenerCommit) {
          if ((await this.commitJetzt(c)) === "offen") throw new ApiFehler("netzwerk", 0);
          continue;
        }
        const t = await this.teilnahme(gruppe);
        if (t.gruppe?.verlassen) return true;
        const selbst = await k.rufen("identitaet");
        const ich = await this.geraetId();
        const eigene = (await k.rufen("mitglieder", g)).filter((m) => gleich(m.identitaet, selbst));
        const weg = eigene.filter((m) => !ids.has(b64(m.geraetId)) && b64(m.geraetId) !== ich).map((m) => m.index);
        const vorhanden = new Set(eigene.map((m) => b64(m.geraetId)));
        const fehlend = [...ids].filter((id) => !vorhanden.has(id));
        let r;
        if (weg.length) {
          r = await this.commitJetzt(c, async () => ({ ausgang: await k.rufen("entfernen", g, weg) }));
        } else if (fehlend.length) {
          const neu = await this.eigenePakete(fehlend, selbst);
          if (!neu.length) return false;
          r = await this.commitJetzt(c, async () => {
            const ausgang = await k.rufen(
              "hinzufuegen",
              g,
              neu.map((x) => x.paket),
            );
            if (!ausgang.welcome) throw new Error("kein Welcome");
            const rahmen = rahmenKodieren({ weg: "eigen", geheimnis: ausB64(t.postfach.id), welcome: ausgang.welcome });
            const umschlaege = [];
            for (const x of neu) {
              const daten = await k.rufen("verschliessen", x.ausweis, selbst, 1, rahmen);
              umschlaege.push({ postfach: b64(x.postfach), daten: b64(daten) });
            }
            return { ausgang, umschlaege };
          });
        } else {
          return true;
        }
        if (r === "offen") throw new ApiFehler("netzwerk", 0);
      }
      return false;
    });
  }

  /** Key packages of the given own devices from the directory (each call consumes one). */
  private async eigenePakete(
    ids: string[],
    selbst: Uint8Array,
  ): Promise<{ paket: Uint8Array; ausweis: Uint8Array; postfach: Uint8Array }[]> {
    const name = this.u.eigenerName?.();
    if (!name || !this.u.api) return [];
    let geraete;
    try {
      geraete = await this.u.api.geraeteAbrufen(name);
    } catch (e) {
      if (e instanceof ApiFehler && e.code === "nicht_gefunden") return [];
      throw e;
    }
    const aus = [];
    for (const x of geraete) {
      const info = await this.u.k.rufen("paketInfo", x.schluesselpaket);
      if (info.benutzername !== name || !gleich(info.identitaet, selbst)) continue;
      if (ids.includes(b64(info.geraetId))) aus.push({ paket: x.schluesselpaket, ausweis: x.ausweis, postfach: x.postfach });
    }
    return aus;
  }
}
