// Envelope frame of a Welcome and the in-person contact QR (see beziehung.ts and protokoll.md).
import type { Mitglied } from "../kern";
import { ausB64, b64, sha256 } from "./bytes";
import type { KontaktGeraet, Weg } from "./kontakte";

const WEG_NR: Record<Weg | "eigen" | "gruppe", number> = { qr: 1, code: 2, name: 3, eigen: 4, gruppe: 5 };
const NR_WEG = ["", "qr", "code", "name", "eigen", "gruppe"] as const;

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

/**
 * QR secret as sent in the frame. From a photo or screenshot one marker byte `0x01` follows the
 * 16-byte secret (PC-03): the QR owner then stores the contact as „unverifiziert“ too. Older
 * clients find no matching secret and show the Welcome as a request („Anfragen“) instead.
 */
export function qrGeheimnisSenden(geheimnis: Uint8Array, ausFoto: boolean): Uint8Array {
  if (!ausFoto) return geheimnis;
  const g = new Uint8Array(geheimnis.length + 1);
  g.set(geheimnis);
  g[geheimnis.length] = 1;
  return g;
}

export function qrGeheimnisLesen(g: Uint8Array): { geheimnis: Uint8Array; ausFoto: boolean } {
  if (g.length === 17 && g[16] === 1) return { geheimnis: g.subarray(0, 16), ausFoto: true };
  return { geheimnis: g, ausFoto: false };
}

/** Stored form of a contact device. */
export function geraetVon(m: Mitglied): KontaktGeraet {
  return { id: b64(m.geraetId), schluessel: b64(m.geraetSchluessel) };
}

export function gleich(a: Uint8Array, b: Uint8Array): boolean {
  return a.length === b.length && a.every((x, i) => x === b[i]);
}
