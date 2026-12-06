// Local contact store (R-03, R-04, R-10): the contact list lives only on the devices, as one
// encrypted record `kontakte` in the Tresor. Each contact is a 2-member MLS group.
//
// States (R-04): `unverifiziert → verifiziert` (QR in person or safety number compared);
// any state → `schluessel_geaendert` when a leaf shows a different account identity. The chat
// is paused in `schluessel_geaendert` until the user acknowledges („Bestätigen“); afterwards the
// contact is `unverifiziert` again, so a verified contact has to be re-verified.
import { ausB64, b64 } from "./bytes";

export type Kontaktzustand = "unverifiziert" | "verifiziert" | "schluessel_geaendert";

/** How the contact was added. */
export type Weg = "qr" | "name" | "code";

/** Group mailbox (server id stable for the group's lifetime; token of the current epoch). */
export interface Gruppenpostfach {
  id: string;
  token: string;
  epoche: number;
}

/** A contact device: id and Ed25519 leaf key from its co-signed credential (base64url). */
export interface KontaktGeraet {
  id: string;
  schluessel: string;
}

export interface Kontakt {
  /** Username of the contact. */
  name: string;
  /** Account identity `KontoIdentitaet` (TLS: Ed25519 32 B + ML-DSA-65 1952 B), base64url. */
  identitaet: string;
  zustand: Kontaktzustand;
  /** While `schluessel_geaendert`: the new identity seen in the group, and the state before. */
  neueIdentitaet?: string;
  vorher?: Exclude<Kontaktzustand, "schluessel_geaendert">;
  /** MLS group id (32 random bytes), base64url – also the contact's key in the store. */
  gruppe: string;
  postfach: Gruppenpostfach;
  /** Devices of the contact seen in the group, all co-signed by `identitaet`. */
  geraete: KontaktGeraet[];
  weg: Weg;
  /** Milliseconds since the epoch. */
  angelegt: number;
}

/** Store access (the Tresor or a fake in tests). */
export interface JsonAblage {
  lesenJson<T>(name: string): Promise<T | undefined>;
  schreibenJson(name: string, wert: unknown): Promise<void>;
}

const DATENSATZ = "kontakte";

interface Datensatz {
  v: 1;
  kontakte: Kontakt[];
}

/** Ed25519 and ML-DSA-65 public keys of an encoded account identity. */
export function identitaetTeilen(identitaet: Uint8Array): { ed25519: Uint8Array; mldsa: Uint8Array } {
  let pos = 0;
  const feld = (): Uint8Array => {
    const erstes = identitaet[pos];
    if (erstes === undefined) throw new Error("Identität unvollständig");
    const laengen = [1, 2, 4] as const;
    const breite = laengen[erstes >> 6];
    if (!breite) throw new Error("Identität ungültig");
    let laenge = erstes & 0x3f;
    for (let i = 1; i < breite; i++) laenge = (laenge << 8) | (identitaet[pos + i] ?? 0);
    pos += breite;
    const wert = identitaet.slice(pos, pos + laenge);
    if (wert.length !== laenge) throw new Error("Identität unvollständig");
    pos += laenge;
    return wert;
  };
  const ed25519 = feld();
  const mldsa = feld();
  if (pos !== identitaet.length || ed25519.length !== 32 || mldsa.length !== 1952) {
    throw new Error("Identität ungültig");
  }
  return { ed25519, mldsa };
}

// State machine (pure; the store below persists the results).

/** In-person QR or compared safety number. Not allowed while a key change is unacknowledged. */
export function verifizieren(k: Kontakt): Kontakt {
  if (k.zustand === "schluessel_geaendert") throw new Error("Schlüsseländerung zuerst bestätigen");
  return { ...k, zustand: "verifiziert" };
}

/** A leaf with another account identity appeared: pause the chat. */
export function schluesselGeaendert(k: Kontakt, neueIdentitaet: string): Kontakt {
  if (k.zustand === "schluessel_geaendert") {
    return { ...k, neueIdentitaet };
  }
  return { ...k, zustand: "schluessel_geaendert", vorher: k.zustand, neueIdentitaet };
}

/** „Bestätigen“: adopt the new identity; the contact is unverified again. */
export function bestaetigen(k: Kontakt): Kontakt {
  if (k.zustand !== "schluessel_geaendert" || !k.neueIdentitaet) return k;
  const { neueIdentitaet, vorher: _vorher, ...rest } = k;
  return { ...rest, identitaet: neueIdentitaet, zustand: "unverifiziert", geraete: [] };
}

/** Whether sending and showing new messages is paused. */
export function pausiert(k: Kontakt): boolean {
  return k.zustand === "schluessel_geaendert";
}

/** Encrypted contact list of this device. */
export class Kontakte {
  private liste: Kontakt[] | undefined;
  /** Called after every stored change (own-device sync, BA-09). */
  beiAenderung: (() => void) | undefined;

  constructor(private readonly ablage: JsonAblage) {}

  private async laden(): Promise<Kontakt[]> {
    if (!this.liste) {
      const d = await this.ablage.lesenJson<Datensatz>(DATENSATZ);
      this.liste = d?.kontakte ?? [];
    }
    return this.liste;
  }

  private async sichern(): Promise<void> {
    await this.ablage.schreibenJson(DATENSATZ, { v: 1, kontakte: this.liste ?? [] } satisfies Datensatz);
    this.beiAenderung?.();
  }

  /** Forgets the decrypted list (lock). */
  vergessen(): void {
    this.liste = undefined;
  }

  async alle(): Promise<Kontakt[]> {
    return [...(await this.laden())].sort((a, b) => a.name.localeCompare(b.name, "de"));
  }

  async zuGruppe(gruppe: Uint8Array | string): Promise<Kontakt | undefined> {
    const id = typeof gruppe === "string" ? gruppe : b64(gruppe);
    return (await this.laden()).find((k) => k.gruppe === id);
  }

  async zuName(name: string): Promise<Kontakt | undefined> {
    return (await this.laden()).find((k) => k.name === name);
  }

  /** Adds or replaces (same group) a contact. */
  async speichern(k: Kontakt): Promise<Kontakt> {
    const liste = await this.laden();
    const i = liste.findIndex((x) => x.gruppe === k.gruppe);
    if (i >= 0) liste[i] = k;
    else liste.push(k);
    await this.sichern();
    return k;
  }

  /** Applies `aendern` to the contact of `gruppe` and stores the result. */
  async aendern(gruppe: string, aendern: (k: Kontakt) => Kontakt): Promise<Kontakt> {
    const k = await this.zuGruppe(gruppe);
    if (!k) throw new Error("Kontakt nicht gefunden");
    return this.speichern(aendern(k));
  }

  async entfernen(gruppe: string): Promise<void> {
    const liste = await this.laden();
    this.liste = liste.filter((k) => k.gruppe !== gruppe);
    await this.sichern();
  }

  /** Local search by name only (no server lookup). */
  async suchen(text: string): Promise<Kontakt[]> {
    const t = text.trim().toLocaleLowerCase("de");
    const alle = await this.alle();
    return t ? alle.filter((k) => k.name.toLocaleLowerCase("de").includes(t)) : alle;
  }
}

/** Identity bytes of a contact. */
export function identitaetBytes(k: Kontakt): Uint8Array {
  return ausB64(k.identitaet);
}

const SICHERHEITS_PRAEFIX = "sicherer-chat:sicherheitsnummer:";

/**
 * Scanned safety-number QR: the kern's 65-byte payload (the same on both sides) and the
 * 16-byte identity fingerprint of the account that shows it (absent in QRs of older versions).
 */
export interface SicherheitsQr {
  qr: Uint8Array;
  von?: Uint8Array;
}

/**
 * QR text of a safety number: payload plus the shower's fingerprint, so a screenshot of the own
 * QR is recognised and does not verify (PC-03).
 */
export function sicherheitsQrKodieren(qr: Uint8Array, von: Uint8Array): string {
  return `${SICHERHEITS_PRAEFIX}${b64(qr)}:${b64(von)}`;
}

/** Parses a scanned safety-number QR; undefined for any other QR. */
export function sicherheitsQrLesen(text: string): SicherheitsQr | undefined {
  if (!text.startsWith(SICHERHEITS_PRAEFIX)) return undefined;
  const teile = text.slice(SICHERHEITS_PRAEFIX.length).split(":");
  if (teile.length > 2) return undefined;
  try {
    const qr = ausB64(teile[0] ?? "");
    if (qr.length !== 65 || qr[0] !== 1) return undefined;
    if (teile.length === 1) return { qr };
    const von = ausB64(teile[1] ?? "");
    return von.length === 16 ? { qr, von } : undefined;
  } catch {
    return undefined;
  }
}

/**
 * Compares a scanned QR with the own safety number: „eigener“ when it is the own QR (screenshot
 * or mirror), „falsch“ on any mismatch or when it comes from another account than the contact.
 */
export function sicherheitsQrPruefen(
  s: SicherheitsQr,
  nummer: Uint8Array,
  eigen: Uint8Array,
  kontakt: Uint8Array,
): "passt" | "eigener" | "falsch" {
  const gleich = (a: Uint8Array, b: Uint8Array) => a.length === b.length && a.every((x, i) => x === b[i]);
  if (s.von && gleich(s.von, eigen)) return "eigener";
  if (!gleich(s.qr, nummer)) return "falsch";
  return !s.von || gleich(s.von, kontakt) ? "passt" : "falsch";
}
