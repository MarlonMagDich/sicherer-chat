// Web `Schluesselablage`: the AES-256-GCM data key is wrapped (AES-GCM, fresh IV) under the
// passphrase-derived KEK and stored in one record together with the derivation parameters, so
// a passphrase change replaces both atomically. Unwrapped keys are non-extractable; the data
// key is extractable only transiently inside `einrichten`/`umschluesseln` to be wrapped.
import { ausB64, b64, wischen, zufall } from "../../lib/bytes";
import type { Ableitung, Schluesselablage, Speicher } from "../typen";

const EINTRAG = "datenschluessel";
const AAD = new TextEncoder().encode("sicherer-chat/datenschluessel/v1");
const GCM = { name: "AES-GCM", length: 256 } as const;

interface Eintrag {
  v: 1;
  salz: string;
  m: number;
  t: number;
  iv: string;
  huelle: string;
}

async function kekImport(kek: Uint8Array): Promise<CryptoKey> {
  try {
    return await crypto.subtle.importKey("raw", kek as BufferSource, "AES-GCM", false, [
      "wrapKey",
      "unwrapKey",
    ]);
  } finally {
    wischen(kek);
  }
}

export class WebSchluesselablage implements Schluesselablage {
  constructor(private readonly speicher: Speicher) {}

  private async eintrag(): Promise<Eintrag | undefined> {
    const roh = await this.speicher.lesen("ablage", EINTRAG);
    if (!roh) return undefined;
    const e = JSON.parse(new TextDecoder().decode(roh)) as Eintrag;
    if (e.v !== 1) throw new Error("Unbekanntes Schlüsselformat");
    return e;
  }

  private async wrappen(daten: CryptoKey, kek: CryptoKey, a: Ableitung): Promise<void> {
    const iv = zufall(12);
    const huelle = await crypto.subtle.wrapKey("raw", daten, kek, {
      name: "AES-GCM",
      iv: iv as BufferSource,
      additionalData: AAD,
    });
    const e: Eintrag = {
      v: 1,
      salz: b64(a.salz),
      m: a.speicherKib,
      t: a.durchlaeufe,
      iv: b64(iv),
      huelle: b64(new Uint8Array(huelle)),
    };
    await this.speicher.schreiben("ablage", EINTRAG, new TextEncoder().encode(JSON.stringify(e)));
  }

  private async unwrappen(
    e: Eintrag,
    kek: CryptoKey,
    exportierbar: boolean,
  ): Promise<CryptoKey | undefined> {
    try {
      return await crypto.subtle.unwrapKey(
        "raw",
        ausB64(e.huelle) as BufferSource,
        kek,
        { name: "AES-GCM", iv: ausB64(e.iv) as BufferSource, additionalData: AAD },
        GCM,
        exportierbar,
        ["encrypt", "decrypt"],
      );
    } catch {
      return undefined; // wrong KEK (GCM tag mismatch)
    }
  }

  async vorhanden(): Promise<boolean> {
    return (await this.eintrag()) !== undefined;
  }

  async ableitung(): Promise<Ableitung | undefined> {
    const e = await this.eintrag();
    return e && { salz: ausB64(e.salz), speicherKib: e.m, durchlaeufe: e.t };
  }

  async einrichten(kek: Uint8Array, ableitung: Ableitung): Promise<CryptoKey> {
    const k = await kekImport(kek);
    const daten = await crypto.subtle.generateKey(GCM, true, ["encrypt", "decrypt"]);
    await this.wrappen(daten, k, ableitung);
    const e = await this.eintrag();
    const nutzbar = e && (await this.unwrappen(e, k, false));
    if (!nutzbar) throw new Error("Schlüssel konnte nicht eingerichtet werden");
    return nutzbar;
  }

  async entsperren(kek: Uint8Array): Promise<CryptoKey | undefined> {
    const k = await kekImport(kek);
    const e = await this.eintrag();
    return e && this.unwrappen(e, k, false);
  }

  async umschluesseln(alt: Uint8Array, neu: Uint8Array, ableitung: Ableitung): Promise<boolean> {
    const [ka, kn] = await Promise.all([kekImport(alt), kekImport(neu)]);
    const e = await this.eintrag();
    const daten = e && (await this.unwrappen(e, ka, true));
    if (!daten) return false;
    await this.wrappen(daten, kn, ableitung);
    return true;
  }

  async loeschen(): Promise<void> {
    await this.speicher.entfernen("ablage", EINTRAG);
  }
}
