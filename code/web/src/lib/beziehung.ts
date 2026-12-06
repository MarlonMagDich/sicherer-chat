// Relationship setup (R-03, R-10). The initiator fetches the other account's key packages,
// creates a 2-member MLS group (all devices of both accounts as leaves), registers the group
// mailbox with exporter-derived id and token, and sends the Welcome in an X-Wing envelope:
//
// - QR in person and invite code: to every device inbox of the contact (envelope art 1). The
//   frame carries the one-time QR secret or the code, so the recipient joins automatically
//   (QR → „verifiziert“ on both sides, code → „unverifiziert“).
// - Username: into the contact-request mailbox of the account (envelope art 2, one envelope
//   per device; each device opens only its own). The recipient joins the group locally to learn
//   the authenticated name and identity, and shows it under „Anfragen“: Annehmen keeps it,
//   Ablehnen deletes the group locally and tells the sender nothing.
//
// Frame inside the envelope: `u8 version=1 ‖ u8 weg (1 qr, 2 code, 3 name, 4 own device, 5 group;
// for 4 and 5 secret = 32-byte group mailbox id) ‖ u8 n ‖ secret[n] ‖ Welcome`.
import { welcomeAnnehmen, type Gruppen } from "./gruppenliste";
import type { Mitglied } from "../kern";
import { ApiFehler, type Api, type FremdesGeraet } from "./api";
import { ausB64, b64, sha256, zufall } from "./bytes";
import type { KernZugriff } from "./konto";
import {
  Kontakte,
  type Gruppenpostfach,
  type JsonAblage,
  type Kontakt,
  type KontaktGeraet,
  type Weg,
} from "./kontakte";

/** Relay requests (the WebSocket `Verbindung` or a fake). */
export interface Relais {
  anfrage(typ: string, felder?: Record<string, unknown>): Promise<Record<string, unknown>>;
}

export interface Umgebung {
  api: Api;
  k: KernZugriff;
  relais: () => Promise<Relais>;
  kontakte: Kontakte;
  ablage: JsonAblage;
  /** Saves the crypto state (after every state change). */
  speichern: () => Promise<void>;
  name: string;
  /** Device inbox token. */
  postfachToken: () => Uint8Array;
  /** Group store (group Welcomes are ignored without it). */
  gruppen?: Gruppen;
  /** Welcome from an own other device (BA-09); `geheimnis` = the chat's mailbox id. */
  eigenesWelcome?: (geheimnis: Uint8Array, welcome: Uint8Array) => Promise<unknown>;
}

const WEG_NR: Record<Weg | "eigen" | "gruppe", number> = { qr: 1, code: 2, name: 3, eigen: 4, gruppe: 5 };
const NR_WEG = ["", "qr", "code", "name", "eigen", "gruppe"] as const;

/** Validity of an own QR secret. */
export const QR_GUELTIG_MS = 15 * 60_000;
/** Own invite codes are remembered as long as the server keeps them valid. */
export const CODE_GUELTIG_MS = 24 * 3600_000;

export interface Rahmen {
  weg: Weg | "eigen" | "gruppe";
  geheimnis: Uint8Array;
  welcome: Uint8Array;
}

export function rahmenKodieren(r: Rahmen): Uint8Array {
  if (r.geheimnis.length > 255) throw new Error("Geheimnis zu lang");
  const out = new Uint8Array(3 + r.geheimnis.length + r.welcome.length);
  out.set([1, WEG_NR[r.weg], r.geheimnis.length]);
  out.set(r.geheimnis, 3);
  out.set(r.welcome, 3 + r.geheimnis.length);
  return out;
}

export function rahmenLesen(d: Uint8Array): Rahmen {
  const n = d[2] ?? 0;
  const weg = NR_WEG[d[1] ?? 0];
  if (d[0] !== 1 || !weg || d.length < 4 + n) throw new Error("Rahmen ungültig");
  return { weg, geheimnis: d.slice(3, 3 + n), welcome: d.slice(3 + n) };
}

/** Canonical form of an invite code (as the server parses it). */
export function codeNormal(code: string): string {
  return code.toLowerCase().replace(/[-\s]/g, "").replace(/o/g, "0").replace(/[il]/g, "1");
}

/** Pending contact request (the group is already joined locally). */
export interface Anfrage {
  gruppe: string;
  name: string;
  identitaet: string;
  /** Group mailbox as derived at join time (the server id stays fixed from then on). */
  postfach: Gruppenpostfach;
  eingegangen: number;
}

/** Locally remembered secrets of own QR codes and invite codes, plus pending requests. */
interface Lokal {
  v: 1;
  qr: { geheimnis: string; bis: number }[];
  codes: { code: string; bis: number }[];
  anfragen: Anfrage[];
}

const LOKAL = "beziehungen";

async function lokalLesen(a: JsonAblage, jetzt = Date.now()): Promise<Lokal> {
  const l = (await a.lesenJson<Lokal>(LOKAL)) ?? { v: 1, qr: [], codes: [], anfragen: [] };
  return {
    ...l,
    qr: l.qr.filter((q) => q.bis > jetzt),
    codes: l.codes.filter((c) => c.bis > jetzt),
  };
}

/** Error with a German text for the UI. */
export class BeziehungsFehler extends Error {
  override name = "BeziehungsFehler";
}

/** Short identity fingerprint used in the in-person QR (first 16 bytes of SHA-256). */
export async function fingerabdruck(identitaet: Uint8Array): Promise<Uint8Array> {
  return (await sha256(identitaet)).slice(0, 16);
}

/** Content of the in-person QR: username, identity fingerprint and one-time secret. */
export interface QrKontakt {
  name: string;
  fingerabdruck: Uint8Array;
  geheimnis: Uint8Array;
}

const QR_PRAEFIX = "sicherer-chat:kontakt:1:";

export function qrKodieren(q: QrKontakt): string {
  return `${QR_PRAEFIX}${q.name}:${b64(q.fingerabdruck)}:${b64(q.geheimnis)}`;
}

/** Parses a scanned QR; undefined if it is not a contact QR of this app. */
export function qrLesen(text: string): QrKontakt | undefined {
  if (!text.startsWith(QR_PRAEFIX)) return undefined;
  const teile = text.slice(QR_PRAEFIX.length).split(":");
  if (teile.length !== 3) return undefined;
  const [name, fp, geheimnis] = teile as [string, string, string];
  if (!/^[a-z0-9_.]{3,32}$/.test(name) || !/^[\w-]+$/.test(fp + geheimnis)) return undefined;
  try {
    const q = { name, fingerabdruck: ausB64(fp), geheimnis: ausB64(geheimnis) };
    return q.fingerabdruck.length === 16 && q.geheimnis.length === 16 ? q : undefined;
  } catch {
    return undefined;
  }
}

/** Stored form of a contact device. */
export function geraetVon(m: Mitglied): KontaktGeraet {
  return { id: b64(m.geraetId), schluessel: b64(m.geraetSchluessel) };
}

export function gleich(a: Uint8Array, b: Uint8Array): boolean {
  return a.length === b.length && a.every((x, i) => x === b[i]);
}

export class Beziehungen {
  constructor(private readonly u: Umgebung) {}

  // ---- own secrets ----

  /** New one-time QR secret (valid 15 min) for the in-person QR. */
  async qrGeheimnis(): Promise<Uint8Array> {
    const g = zufall(16);
    const l = await lokalLesen(this.u.ablage);
    l.qr.push({ geheimnis: b64(g), bis: Date.now() + QR_GUELTIG_MS });
    await this.u.ablage.schreibenJson(LOKAL, l);
    return g;
  }

  /** Creates a contact invite code on the server and remembers it locally. */
  async codeErstellen(): Promise<string> {
    const code = await this.u.api.kontaktcodeErstellen();
    const l = await lokalLesen(this.u.ablage);
    l.codes.push({ code: codeNormal(code), bis: Date.now() + CODE_GUELTIG_MS });
    await this.u.ablage.schreibenJson(LOKAL, l);
    return code;
  }

  async anfragen(): Promise<Anfrage[]> {
    return (await lokalLesen(this.u.ablage)).anfragen;
  }

  // ---- initiator ----

  /**
   * Sets up the relationship with account `name`. `fingerabdruck`: expected identity
   * fingerprint from an in-person QR (mismatch → abort, nothing sent).
   */
  async aufbauen(
    name: string,
    weg: Weg,
    optionen: { geheimnis?: Uint8Array; fingerabdruck?: Uint8Array } = {},
  ): Promise<Kontakt> {
    const { api, k } = this.u;
    if (name === this.u.name) throw new BeziehungsFehler("Das bist du selbst.");
    if (await this.u.kontakte.zuName(name)) throw new BeziehungsFehler(`${name} ist schon ein Kontakt.`);
    let geraete: FremdesGeraet[];
    try {
      geraete = await api.geraeteAbrufen(name);
    } catch (e) {
      if (e instanceof ApiFehler && e.code === "nicht_gefunden") {
        throw new BeziehungsFehler("Diesen Benutzernamen gibt es nicht.");
      }
      throw e;
    }
    const infos: Mitglied[] = [];
    for (const g of geraete) infos.push(await k.rufen("paketInfo", g.schluesselpaket));
    const identitaet = infos[0]?.identitaet;
    if (!identitaet || infos.some((i) => i.benutzername !== name || !gleich(i.identitaet, identitaet))) {
      throw new BeziehungsFehler("Die Schlüssel dieses Kontos sind widersprüchlich.");
    }
    if (optionen.fingerabdruck && !gleich(await fingerabdruck(identitaet), optionen.fingerabdruck)) {
      throw new BeziehungsFehler("Der QR-Code passt nicht zu den Schlüsseln dieses Kontos.");
    }
    const eigene = await api.geraeteAbrufen(this.u.name).catch((e: unknown) => {
      if (e instanceof ApiFehler && e.code === "nicht_gefunden") return [];
      throw e;
    });

    const gruppe = await k.rufen("gruppeErstellen");
    try {
      const pakete = [...geraete, ...eigene].map((g) => g.schluesselpaket);
      const ausgang = await k.rufen("hinzufuegen", gruppe, pakete);
      // No mailbox exists yet, so nobody can race this commit: merge it right away.
      await k.rufen("bestaetigt", gruppe);
      if (!ausgang.welcome) throw new Error("kein Welcome");
      const p = await k.rufen("postfach", gruppe);
      const relais = await this.u.relais();
      await relais.anfrage("gruppe_anlegen", { postfach: b64(p.id), token: b64(p.token), epoche: p.epoche });

      const geheimnis =
        weg === "qr"
          ? (optionen.geheimnis ?? new Uint8Array())
          : weg === "code"
            ? new TextEncoder().encode(codeNormal(new TextDecoder().decode(optionen.geheimnis)))
            : new Uint8Array();
      const rahmen = rahmenKodieren({ weg, geheimnis, welcome: ausgang.welcome });
      for (const g of geraete) {
        const art = weg === "name" ? 2 : 1;
        const daten = b64(await k.rufen("verschliessen", g.ausweis, identitaet, art, rahmen));
        if (weg === "name") await relais.anfrage("einwerfen", { ziel: "anfrage", name, daten });
        else await relais.anfrage("einwerfen", { ziel: "geraet", postfach: b64(g.postfach), daten });
      }
      if (eigene.length) {
        const selbst = await k.rufen("identitaet");
        const r = rahmenKodieren({ weg: "eigen", geheimnis: p.id, welcome: ausgang.welcome });
        for (const g of eigene) {
          const daten = b64(await k.rufen("verschliessen", g.ausweis, selbst, 1, r));
          await relais.anfrage("einwerfen", { ziel: "geraet", postfach: b64(g.postfach), daten });
        }
      }
      const kontakt = await this.u.kontakte.speichern({
        name,
        identitaet: b64(identitaet),
        zustand: weg === "qr" ? "verifiziert" : "unverifiziert",
        gruppe: b64(gruppe),
        postfach: { id: b64(p.id), token: b64(p.token), epoche: p.epoche },
        geraete: infos.map(geraetVon),
        weg,
        angelegt: Date.now(),
      });
      await this.u.speichern();
      return kontakt;
    } catch (e) {
      await k.rufen("gruppeLoeschen", gruppe).catch(() => undefined);
      await this.u.speichern().catch(() => undefined);
      throw e;
    }
  }

  /** Redeems an invite code and sets up the relationship with its creator. */
  async codeEinloesen(code: string): Promise<Kontakt> {
    const name = await this.u.api.kontaktcodeEinloesen(code.trim());
    return this.aufbauen(name, "code", { geheimnis: new TextEncoder().encode(code) });
  }

  // ---- recipient ----

  /** Fetches and processes device inbox and contact-request mailbox. Returns new contacts. */
  async eingangAbholen(): Promise<Kontakt[]> {
    const relais = await this.u.relais();
    const neu: Kontakt[] = [];
    const token = b64(this.u.postfachToken());
    for (const ziel of [{ ziel: "geraet", token }, { ziel: "anfrage" }]) {
      for (;;) {
        const a = (await relais.anfrage("abholen", ziel)) as {
          eintraege: { seq: number; daten: string }[];
          mehr: boolean;
        };
        for (const e of a.eintraege) {
          const k = await this.umschlagVerarbeiten(ausB64(e.daten)).catch(() => undefined);
          if (k) neu.push(k);
        }
        const letzte = a.eintraege.at(-1);
        if (letzte) await relais.anfrage("quittieren", { ...ziel, bis: letzte.seq });
        if (!a.mehr || !letzte) break;
      }
    }
    return neu;
  }

  /**
   * One envelope: joins the group if it is addressed to this device. Envelopes for other
   * devices of this account fail to open and are skipped silently.
   */
  async umschlagVerarbeiten(umschlag: Uint8Array): Promise<Kontakt | undefined> {
    const { k } = this.u;
    let offen;
    try {
      offen = await k.rufen("oeffnen", umschlag);
    } catch {
      return undefined;
    }
    const r = rahmenLesen(offen.nutzlast);
    // Welcomes from own other devices (secret = mailbox id): accepted only for chats announced
    // in the „Konto-Gruppe“ (kontogruppe.ts), otherwise kept until such an item arrives.
    if (r.weg === "eigen") {
      if (offen.art === 1) await this.u.eigenesWelcome?.(r.geheimnis, r.welcome);
      return undefined;
    }
    if (r.weg === "gruppe") {
      const { gruppen } = this.u;
      if (offen.art === 1 && gruppen) await welcomeAnnehmen({ ...this.u, gruppen }, r.welcome, r.geheimnis);
      return undefined;
    }
    const gruppe = await k.rufen("beitreten", r.welcome);
    const id = b64(gruppe);
    const verwerfen = async () => {
      await k.rufen("gruppeLoeschen", gruppe).catch(() => undefined);
      await this.u.speichern();
      return undefined;
    };
    const selbst = await k.rufen("identitaet");
    const fremde = (await k.rufen("mitglieder", gruppe)).filter((m) => !gleich(m.identitaet, selbst));
    const erste = fremde[0];
    // A contact group holds exactly one other account.
    if (
      !erste ||
      fremde.some((m) => m.benutzername !== erste.benutzername || !gleich(m.identitaet, erste.identitaet))
    ) {
      return verwerfen();
    }
    if ((await this.u.kontakte.zuGruppe(id)) || (await this.u.kontakte.zuName(erste.benutzername))) {
      return verwerfen();
    }
    const l = await lokalLesen(this.u.ablage);
    if (l.anfragen.some((a) => a.name === erste.benutzername)) return verwerfen();

    let weg: Weg | undefined;
    if (offen.art === 1 && r.weg === "qr") {
      const i = l.qr.findIndex((q) => gleich(ausB64(q.geheimnis), r.geheimnis));
      if (i >= 0) {
        l.qr.splice(i, 1);
        weg = "qr";
      }
    } else if (offen.art === 1 && r.weg === "code") {
      const code = new TextDecoder().decode(r.geheimnis);
      const i = l.codes.findIndex((c) => c.code === code);
      if (i >= 0) {
        l.codes.splice(i, 1);
        weg = "code";
      }
    }
    const postfach = await this.postfach(gruppe);
    if (!weg) {
      // Username request, or a Welcome without a matching secret: ask the user.
      l.anfragen.push({
        gruppe: id,
        name: erste.benutzername,
        identitaet: b64(erste.identitaet),
        postfach,
        eingegangen: Date.now(),
      });
      await this.u.ablage.schreibenJson(LOKAL, l);
      await this.u.speichern();
      return undefined;
    }
    await this.u.ablage.schreibenJson(LOKAL, l);
    const kontakt = await this.kontaktAnlegen(gruppe, erste.benutzername, erste.identitaet, weg, fremde, postfach);
    await this.u.speichern();
    return kontakt;
  }

  private async postfach(gruppe: Uint8Array): Promise<Gruppenpostfach> {
    const p = await this.u.k.rufen("postfach", gruppe);
    return { id: b64(p.id), token: b64(p.token), epoche: p.epoche };
  }

  private kontaktAnlegen(
    gruppe: Uint8Array,
    name: string,
    identitaet: Uint8Array,
    weg: Weg,
    fremde: Mitglied[],
    postfach: Gruppenpostfach,
  ): Promise<Kontakt> {
    return this.u.kontakte.speichern({
      name,
      identitaet: b64(identitaet),
      zustand: weg === "qr" ? "verifiziert" : "unverifiziert",
      gruppe: b64(gruppe),
      postfach,
      geraete: fremde.map(geraetVon),
      weg,
      angelegt: Date.now(),
    });
  }

  /** „Annehmen“: the request becomes a contact (unverified). */
  async annehmen(gruppe: string): Promise<Kontakt> {
    const l = await lokalLesen(this.u.ablage);
    const a = l.anfragen.find((x) => x.gruppe === gruppe);
    if (!a) throw new BeziehungsFehler("Diese Anfrage gibt es nicht mehr.");
    const g = ausB64(gruppe);
    const selbst = await this.u.k.rufen("identitaet");
    const fremde = (await this.u.k.rufen("mitglieder", g)).filter((m) => !gleich(m.identitaet, selbst));
    const kontakt = await this.kontaktAnlegen(g, a.name, ausB64(a.identitaet), "name", fremde, a.postfach);
    l.anfragen = l.anfragen.filter((x) => x.gruppe !== gruppe);
    await this.u.ablage.schreibenJson(LOKAL, l);
    return kontakt;
  }

  /** „Ablehnen“: deletes the joined group locally; the sender is not told. */
  async ablehnen(gruppe: string): Promise<void> {
    const l = await lokalLesen(this.u.ablage);
    l.anfragen = l.anfragen.filter((x) => x.gruppe !== gruppe);
    await this.u.ablage.schreibenJson(LOKAL, l);
    await this.u.k.rufen("gruppeLoeschen", ausB64(gruppe)).catch(() => undefined);
    await this.u.speichern();
  }
}
