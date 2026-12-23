// Encrypted local store („Tresor“) on `plattform.Speicher`. Every record is AES-256-GCM under
// the non-extractable data key (fresh 12-byte IV, record name as associated data, so records
// cannot be swapped). The data key is wrapped by `plattform.Schluesselablage` under a KEK =
// Argon2id(passphrase) from the crypto core (64 MiB, t = 3, 16-byte salt).
//
// Record layout: u8 version = 1 ‖ IV(12) ‖ ciphertext+tag.
//
// Record names are not stored in plaintext (PC-13): the stored key is `n1:` ‖ base64url(
// HMAC-SHA-256(name key, name)); the random 32-byte name key is itself a record `namen`
// (encrypted under the data key). Stores from before are migrated once on unlock.
import { rufen } from "../kern";
import type { Ableitung, Plattform } from "../plattform";
import { b64, wischen, zufall } from "./bytes";

export type Ableiten = (
  passphrase: Uint8Array,
  salz: Uint8Array,
  speicherKib: number,
  durchlaeufe: number,
) => Promise<Uint8Array>;

/** Argon2id parameters for new or changed passphrases. */
export const STANDARD = { speicherKib: 64 * 1024, durchlaeufe: 3 } as const;
const VERSION = 1;
const AAD_PRAEFIX = "sicherer-chat/datensatz/v1\0";
/** Stored name of the record holding the name key. */
const NAMEN = "namen";
const NAME_PRAEFIX = "n1:";

const argon2id: Ableiten = (p, s, m, t) => rufen("argon2id", p, s, m, t);

function kodieren(passphrase: string): Uint8Array {
  return new TextEncoder().encode(passphrase.normalize("NFKC"));
}

export class Tresor {
  private schluessel: CryptoKey | undefined;
  private namen: CryptoKey | undefined;

  constructor(
    private readonly p: Plattform,
    private readonly ableiten: Ableiten = argon2id,
    private readonly parameter: { speicherKib: number; durchlaeufe: number } = STANDARD,
  ) {}

  get offen(): boolean {
    return this.schluessel !== undefined && this.namen !== undefined;
  }

  /** Whether this device holds an account store. */
  eingerichtet(): Promise<boolean> {
    return this.p.schluesselablage.vorhanden();
  }

  private async kek(passphrase: string, a: Ableitung): Promise<Uint8Array> {
    const p = kodieren(passphrase);
    try {
      return await this.ableiten(p, a.salz, a.speicherKib, a.durchlaeufe);
    } finally {
      wischen(p);
    }
  }

  private neueAbleitung(): Ableitung {
    return { salz: zufall(16), ...this.parameter };
  }

  /** Creates the data key for a new account (replaces any old store) and opens the store. */
  async einrichten(passphrase: string): Promise<void> {
    await this.p.speicher.leeren();
    const a = this.neueAbleitung();
    this.schluessel = await this.p.schluesselablage.einrichten(await this.kek(passphrase, a), a);
    await this.namenOeffnen();
  }

  /** Opens the store; false for a wrong passphrase. */
  async entsperren(passphrase: string): Promise<boolean> {
    const a = await this.p.schluesselablage.ableitung();
    if (!a) return false;
    this.schluessel = await this.p.schluesselablage.entsperren(await this.kek(passphrase, a));
    if (this.schluessel) await this.namenOeffnen();
    return this.offen;
  }

  // ---- passkey (AE-23): a second way to the same data key, only on this device ----

  /** Whether a passkey is set up here (and this platform can ask for it). */
  async passkeyEingerichtet(): Promise<boolean> {
    return !!this.p.passkey && (await this.p.schluesselablage.passkeyDaten()) !== undefined;
  }

  /** Sets up a passkey; the passphrase is checked first, before any system dialog. */
  async passkeyEinrichten(passphrase: string): Promise<"ok" | "falsche_passphrase" | "nicht_unterstuetzt"> {
    const a = await this.p.schluesselablage.ableitung();
    if (!a || !this.p.passkey) return "nicht_unterstuetzt";
    const kek = await this.kek(passphrase, a);
    try {
      if (!(await this.p.schluesselablage.entsperren(kek.slice()))) return "falsche_passphrase";
      const neu = await this.p.passkey.anlegen();
      if (!neu) return "nicht_unterstuetzt";
      const ok = await this.p.schluesselablage.passkeyEinrichten(kek.slice(), neu.geheimnis, neu.daten);
      return ok ? "ok" : "falsche_passphrase";
    } finally {
      wischen(kek);
    }
  }

  /** Asks for the passkey and opens the store; false if there is none or it does not fit. */
  async entsperrenMitPasskey(signal?: AbortSignal): Promise<boolean> {
    const d = await this.p.schluesselablage.passkeyDaten();
    const geheimnis = d && (await this.p.passkey?.abfragen(d, signal));
    if (!geheimnis || signal?.aborted) return false;
    const k = await this.p.schluesselablage.passkeyEntsperren(geheimnis);
    // The passphrase may have been faster.
    if (!k || signal?.aborted || this.offen) return false;
    this.schluessel = k;
    await this.namenOeffnen();
    return this.offen;
  }

  passkeyEntfernen(): Promise<void> {
    return this.p.schluesselablage.passkeyLoeschen();
  }

  /** Forgets the data key; records stay encrypted on the device. */
  sperren(): void {
    this.schluessel = undefined;
    this.namen = undefined;
  }

  /** Loads (or creates) the name key and moves records with plaintext names (PC-13). */
  private async namenOeffnen(): Promise<void> {
    let roh = await this.rohLesen(NAMEN);
    if (!roh) {
      roh = zufall(32);
      await this.rohSchreiben(NAMEN, roh);
    }
    try {
      this.namen = await crypto.subtle.importKey("raw", roh as BufferSource, { name: "HMAC", hash: "SHA-256" }, false, ["sign"]);
    } finally {
      wischen(roh);
    }
    for (const alt of await this.p.speicher.schluessel("daten")) {
      if (alt === NAMEN || alt.startsWith(NAME_PRAEFIX)) continue;
      const daten = await this.rohLesen(alt);
      if (daten) await this.rohSchreiben(await this.intern(alt), daten);
      await this.p.speicher.entfernen("daten", alt);
    }
  }

  /** Stored name of a record. */
  private async intern(name: string): Promise<string> {
    if (!this.namen) throw new Error("Speicher gesperrt");
    const mac = await crypto.subtle.sign("HMAC", this.namen, new TextEncoder().encode(name));
    return NAME_PRAEFIX + b64(new Uint8Array(mac));
  }

  /** Re-wraps the data key under a new passphrase; records are untouched. */
  async passphraseAendern(alt: string, neu: string): Promise<boolean> {
    const a = await this.p.schluesselablage.ableitung();
    if (!a) return false;
    const na = this.neueAbleitung();
    return this.p.schluesselablage.umschluesseln(
      await this.kek(alt, a),
      await this.kek(neu, na),
      na,
    );
  }

  /** Removes all local data and the wrapped key. */
  async loeschen(): Promise<void> {
    this.sperren();
    await this.p.schluesselablage.loeschen();
    await this.p.speicher.leeren();
  }

  private k(): CryptoKey {
    if (!this.schluessel) throw new Error("Speicher gesperrt");
    return this.schluessel;
  }

  async schreiben(name: string, daten: Uint8Array): Promise<void> {
    await this.rohSchreiben(await this.intern(name), daten);
  }

  async lesen(name: string): Promise<Uint8Array | undefined> {
    return this.rohLesen(await this.intern(name));
  }

  /** Writes a record under its stored name (bound as associated data). */
  private async rohSchreiben(name: string, daten: Uint8Array): Promise<void> {
    const iv = zufall(12);
    const ct = await crypto.subtle.encrypt(
      { name: "AES-GCM", iv: iv as BufferSource, additionalData: new TextEncoder().encode(AAD_PRAEFIX + name) },
      this.k(),
      daten as BufferSource,
    );
    const satz = new Uint8Array(1 + 12 + ct.byteLength);
    satz[0] = VERSION;
    satz.set(iv, 1);
    satz.set(new Uint8Array(ct), 13);
    await this.p.speicher.schreiben("daten", name, satz);
  }

  private async rohLesen(name: string): Promise<Uint8Array | undefined> {
    const k = this.k();
    const satz = await this.p.speicher.lesen("daten", name);
    if (!satz) return undefined;
    if (satz[0] !== VERSION || satz.length < 13 + 16) throw new Error("Unbekanntes Datenformat");
    const klar = await crypto.subtle.decrypt(
      { name: "AES-GCM", iv: satz.subarray(1, 13) as BufferSource, additionalData: new TextEncoder().encode(AAD_PRAEFIX + name) },
      k,
      satz.subarray(13) as BufferSource,
    );
    return new Uint8Array(klar);
  }

  async schreibenJson(name: string, wert: unknown): Promise<void> {
    const b = new TextEncoder().encode(JSON.stringify(wert));
    try {
      await this.schreiben(name, b);
    } finally {
      wischen(b);
    }
  }

  async lesenJson<T>(name: string): Promise<T | undefined> {
    const b = await this.lesen(name);
    if (!b) return undefined;
    try {
      return JSON.parse(new TextDecoder().decode(b)) as T;
    } finally {
      wischen(b);
    }
  }

  async entfernen(name: string): Promise<void> {
    await this.p.speicher.entfernen("daten", await this.intern(name));
  }
}
