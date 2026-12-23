// Send side of messaging: offline queue, deposit with epoch retry, Update policy (R-05, R-10).
// Content → MLS encrypt + pad in the kern (PrivateMessage, aad = version) → `einwerfen` into the
// group mailbox with the current token, no sender identity.
import { ApiFehler, wartezeit } from "./api";
import { ausB64, b64, zufall } from "./bytes";

import { regelGueltig, type Regel } from "./selbstloeschen";
import { updateErfolgt, updateFaellig } from "./epochen";
import { Empfang } from "./empfangen";
import { sendenErlaubt, traegtPosition } from "./quittungen";
import type { Ausgang } from "../kern/typen";
import { dateiinfoLesen, dateinameSauber, groessePruefen, verschluesseln, type Dateiinfo } from "./dateien";
import {
  DATEI,
  inhaltKodieren,
  MAX_EIGENE_SEQS,
  MAX_TEXT,
  regelUebernehmen,
  regelzeitGueltig,
  ziel,
  type Chat,
  type Inhalt,
  type Nachricht,
  type Teilnahme,
} from "./inhalt";

export class Senden extends Empfang {
  protected wiederholung = new Map<string, { versuch: number; timer: ReturnType<typeof setTimeout> }>();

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
   * Sends an image or file (R-07): > 25 MB refused (German message); encrypted here with a
   * random key, uploaded for every other device in the group (the server counts a download per
   * device and deletes the blob after the last one or after 4 days), then queued like a text
   * message carrying key, hash and the optional thumbnail. The sender keeps a local copy.
   */
  async dateiSenden(
    gruppe: string,
    datei: { name: string; typ: string; inhalt: Uint8Array; vorschau?: string },
    text = "",
  ): Promise<Nachricht> {
    groessePruefen(datei.inhalt.length);
    const t = text.replace(/\s+$/u, "");
    if (t.length > MAX_TEXT) throw new Error(`Höchstens ${MAX_TEXT} Zeichen.`);
    const api = this.u.api;
    if (!api) throw new Error("kein Server");
    const g = ausB64(gruppe);
    const { blob, schluessel, hash } = await verschluesseln(datei.inhalt);
    const empfaenger = Math.max(1, (await this.u.k.rufen("mitglieder", g)).length - 1);
    const ref = await api.dateiHochladen(blob, empfaenger);
    const info: Dateiinfo = {
      ref,
      schluessel: b64(schluessel),
      hash: b64(hash),
      name: dateinameSauber(datei.name),
      typ: datei.typ.slice(0, 100) || "application/octet-stream",
      groesse: datei.inhalt.length,
    };
    if (datei.vorschau && dateiinfoLesen({ ...info, vorschau: datei.vorschau })?.vorschau) info.vorschau = datei.vorschau;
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
        datei: info,
      };
      await this.u.ablage.schreiben(DATEI(gruppe, n.id), datei.inhalt);
      c.nachrichten.push(n);
      c.aktivitaet = jetzt;
      await this.sichern(c);
      return n;
    });
    await this.ausgang(gruppe).catch(() => undefined);
    return n;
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
      // A stored rule far ahead of the clock (PC-04) is ignored, so it cannot lock the chat.
      const jetzt = this.jetzt();
      const alt = c.regel && regelzeitGueltig(c.regel.zeit, jetzt) ? c.regel.zeit + 1 : 0;
      const zeit = Math.max(jetzt, alt);
      const i: Inhalt = { v: 1, art: "regel", id: b64(zufall(16)), zeit, regel };
      regelUebernehmen(c, { regel, zeit: i.zeit, id: i.id }, jetzt);
      c.steuerAusgang = [...(c.steuerAusgang ?? []), i];
      await this.sichern(c);
    });
    await this.ausgang(gruppe).catch(() => undefined);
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
    await this.welcomesSenden(c);
    if (c.beendet || c.gestoert || (!c.nachrichten.some((n) => n.zustand === "wird_gesendet") && !c.steuerAusgang?.length)) {
      return;
    }
    // Process everything pending first, so we encrypt in the newest epoch; a commit with an
    // unknown outcome must be settled before new messages can be encrypted.
    if (c.offenerCommit && (await this.pflegenJetzt(gruppe)) === "offen") {
      throw new ApiFehler("netzwerk", 0);
    }
    await this.abholenJetzt(gruppe);
    if (c.gestoert) return;
    while (c.steuerAusgang?.length) {
      const k = await this.teilnahme(gruppe);
      if (k.pausiert) return;
      const i = c.steuerAusgang[0]!;
      await this.einwerfenInhalt(c, k, i);
      // By identity: catching up on commits meanwhile may have changed the queue.
      c.steuerAusgang = c.steuerAusgang.filter((x) => x !== i);
      await this.sichern(c);
    }
    for (const n of c.nachrichten) {
      if (n.zustand !== "wird_gesendet") continue;
      const k = await this.teilnahme(gruppe);
      if (k.pausiert) return;
      await this.einwerfen(c, k, n);
    }
    // Update policy (7 days / 100 own messages); failures are retried on the next occasion.
    if (updateFaellig(c.update ?? updateErfolgt(0), this.jetzt())) {
      await this.pflegenJetzt(gruppe).catch(() => undefined);
    }
  }

  /** Encrypts and deposits one queued message; re-encrypts after catching up on commits. */
  private async einwerfen(c: Chat, k: Teilnahme, n: Nachricht): Promise<void> {
    const i: Inhalt = n.datei
      ? { v: 1, art: "datei", id: n.id, zeit: n.zeit, text: n.text, datei: n.datei }
      : { v: 1, art: "text", id: n.id, zeit: n.zeit, text: n.text };
    const a = await this.einwerfenInhalt(c, k, i);
    n.zustand = "gesendet";
    n.seq = a;
    await this.sichern(c);
  }

  /**
   * Encrypt → deposit; returns the seq. `epoche_veraltet`: process commits, encrypt again. Read
   * positions the contact opted out of since they were queued are not sent (undefined).
   */
  protected async einwerfenInhalt(c: Chat, k: Teilnahme, inhalt: Inhalt): Promise<number | undefined> {
    const { k: kern } = this.u;
    const g = ausB64(c.gruppe);
    const relais = await this.u.relais();
    for (let versuch = 0; ; versuch++) {
      if (traegtPosition(inhalt) && !sendenErlaubt(c, k, this.quittungenAn(c.gruppe))) return undefined;
      const daten = await kern.rufen("senden", g, inhaltKodieren(inhalt));
      const epoche = await kern.rufen("epoche", g);
      const erwartet = (await kern.rufen("mitglieder", g)).length;
      await this.u.speichern();
      try {
        const a = await relais.anfrage("einwerfen", { ...ziel(k), epoche, commit: false, erwartet, daten: b64(daten) });
        const seq = Number(a.seq);
        c.tipptSeitEinwurf = 0;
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
          k = await this.teilnahme(c.gruppe);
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
    if (c.beendet || c.gestoert) return "nicht_faellig";
    const k0 = await this.teilnahme(gruppe);
    if (k0.pausiert) return "nicht_faellig";
    // Catch up first: commits of others, or our own pending commit coming back.
    await this.abholenJetzt(gruppe);
    if (c.beendet || c.gestoert) return "nicht_faellig";
    if (!c.offenerCommit && !updateFaellig(c.update ?? updateErfolgt(0), this.jetzt())) return "nicht_faellig";
    return this.commitJetzt(c, async () => ({ ausgang: await this.u.k.rufen("aktualisieren", ausB64(gruppe)) }));
  }

  /**
   * Deposits the pending own commit, or first creates one with `erzeugen` (none pending). The
   * caller has caught up with the mailbox. Welcome envelopes travel in the pending commit and
   * are sent only after the ack (`commitBestaetigt`).
   */
  protected async commitJetzt(
    c: Chat,
    erzeugen?: () => Promise<{ ausgang: Ausgang; umschlaege?: { postfach: string; daten: string }[] }>,
  ): Promise<"bestaetigt" | "verloren" | "offen" | "nicht_faellig"> {
    const { k: kern } = this.u;
    const gruppe = c.gruppe;
    const g = ausB64(gruppe);
    if (c.gestoert) throw new Error("Dieser Chat ist gestört.");
    if (!c.offenerCommit) {
      if (!erzeugen) return "nicht_faellig";
      const { ausgang: a, umschlaege } = await erzeugen();
      c.offenerCommit = { daten: b64(a.commit), epoche: a.epoche, neuerToken: b64(a.neuerToken) };
      if (umschlaege?.length) c.offenerCommit.umschlaege = umschlaege;
      await this.u.speichern();
      await this.sichern(c);
    }
    const o = c.offenerCommit;
    const k = await this.teilnahme(gruppe);
    const relais = await this.u.relais();
    const erwartet = (await kern.rufen("mitglieder", g)).length;
    try {
      await relais.anfrage("einwerfen", {
        ...ziel(k),
        epoche: o.epoche,
        commit: true,
        erwartet,
        neuer_token: o.neuerToken,
        daten: o.daten,
      });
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
    // Accepted. Read on with the old token up to our own commit: the fetch confirms it (as after
    // a lost answer) and our ack counts for the epoch it closes; only then the token moves on.
    try {
      await this.abholenJetzt(gruppe);
    } catch {
      return "offen";
    }
    if (c.offenerCommit?.daten === o.daten) await this.commitBestaetigt(c);
    await this.sichern(c);
    return "bestaetigt";
  }
}
