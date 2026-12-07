// Images and files (R-07, D-04): encrypted on the client, the server stores only padded
// ciphertext and never sees names, types or previews.
//
// Blob v1: plaintext frame `u32 BE length ‖ content ‖ 0x00…` padded to a multiple of 256 KiB,
// split into 256 KiB chunks; chunk i = AES-256-GCM(key, nonce = 0x00000000 ‖ u64 BE i,
// aad = "sicherer-chat/datei/v1" ‖ u32 BE i ‖ u8 last). The key is 32 random bytes per file.
// Key, SHA-256 of the whole blob, name, type, size and an optional small sender-made
// thumbnail travel inside the MLS message (`art: "datei"`); the hash is checked before
// decrypting, GCM authenticates every chunk, the last-flag prevents truncation.
import { ausB64, zufall } from "./bytes";

/** Largest file a user may send: 25 MB (D-04). */
export const MAX_DATEI = 25 * 1024 * 1024;
export const STUECK = 256 * 1024;
const TAG = 16;
const KONTEXT = new TextEncoder().encode("sicherer-chat/datei/v1");
/** Thumbnail limits: edge length (px) and encoded size (base64 characters). */
export const VORSCHAU_KANTE = 96;
export const MAX_VORSCHAU = 12_000;
export const MAX_DATEINAME = 200;

/** File reference inside a message. */
export interface Dateiinfo {
  /** Server capability (base64url, 32 bytes). */
  ref: string;
  /** AES-256 key (base64url). */
  schluessel: string;
  /** SHA-256 of the blob (base64url). */
  hash: string;
  name: string;
  /** MIME type as reported by the sender's browser. */
  typ: string;
  /** Content size in bytes. */
  groesse: number;
  /** Optional data URL (image/jpeg or image/webp) made by the sender. */
  vorschau?: string;
}

export class DateiFehler extends Error {
  override name = "DateiFehler";
}

/** German size text, e.g. „2,4 MB“. */
export function groesseText(n: number): string {
  if (n < 1024) return `${n} B`;
  if (n < 1024 * 1024) return `${(n / 1024).toLocaleString("de-DE", { maximumFractionDigits: 0 })} KB`;
  return `${(n / (1024 * 1024)).toLocaleString("de-DE", { maximumFractionDigits: 1 })} MB`;
}

/** Refuses files above 25 MB with a German message. */
export function groessePruefen(groesse: number): void {
  if (groesse > MAX_DATEI) {
    throw new DateiFehler(`Die Datei ist zu groß (${groesseText(groesse)}). Erlaubt sind höchstens 25 MB.`);
  }
  if (groesse <= 0) throw new DateiFehler("Die Datei ist leer.");
}

function nonce(i: number): Uint8Array<ArrayBuffer> {
  const n = new Uint8Array(12);
  new DataView(n.buffer).setBigUint64(4, BigInt(i));
  return n;
}

function aad(i: number, letztes: boolean): Uint8Array<ArrayBuffer> {
  const a = new Uint8Array(KONTEXT.length + 5);
  a.set(KONTEXT);
  new DataView(a.buffer).setUint32(KONTEXT.length, i);
  a[KONTEXT.length + 4] = letztes ? 1 : 0;
  return a;
}

async function aesSchluessel(roh: Uint8Array<ArrayBuffer>, zweck: KeyUsage): Promise<CryptoKey> {
  return crypto.subtle.importKey("raw", roh, { name: "AES-GCM" }, false, [zweck]);
}

async function sha256(d: Uint8Array<ArrayBuffer>): Promise<Uint8Array> {
  return new Uint8Array(await crypto.subtle.digest("SHA-256", d));
}

/** Encrypts content into a blob; returns blob, key and hash. */
export async function verschluesseln(
  inhalt: Uint8Array,
): Promise<{ blob: Uint8Array<ArrayBuffer>; schluessel: Uint8Array; hash: Uint8Array }> {
  groessePruefen(inhalt.length);
  const roh = zufall(32) as Uint8Array<ArrayBuffer>;
  const k = await aesSchluessel(roh, "encrypt");
  const stuecke = Math.ceil((inhalt.length + 4) / STUECK);
  const rahmen = new Uint8Array(stuecke * STUECK);
  new DataView(rahmen.buffer).setUint32(0, inhalt.length);
  rahmen.set(inhalt, 4);
  const blob = new Uint8Array(stuecke * (STUECK + TAG));
  for (let i = 0; i < stuecke; i++) {
    const c = await crypto.subtle.encrypt(
      { name: "AES-GCM", iv: nonce(i), additionalData: aad(i, i === stuecke - 1) },
      k,
      rahmen.subarray(i * STUECK, (i + 1) * STUECK),
    );
    blob.set(new Uint8Array(c), i * (STUECK + TAG));
  }
  rahmen.fill(0);
  return { blob, schluessel: roh, hash: await sha256(blob) };
}

/** Checks the hash, decrypts every chunk and strips the padding; throws on any mismatch. */
export async function entschluesseln(
  blob: Uint8Array<ArrayBuffer>,
  schluessel: Uint8Array,
  hash: Uint8Array,
): Promise<Uint8Array> {
  const h = await sha256(blob);
  if (h.length !== hash.length || h.some((x, i) => x !== hash[i])) {
    throw new DateiFehler("Die Datei ist beschädigt oder wurde verändert.");
  }
  const laenge = STUECK + TAG;
  if (!blob.length || blob.length % laenge !== 0) throw new DateiFehler("Die Datei ist beschädigt.");
  const stuecke = blob.length / laenge;
  const k = await aesSchluessel(Uint8Array.from(schluessel), "decrypt");
  const rahmen = new Uint8Array(stuecke * STUECK);
  try {
    for (let i = 0; i < stuecke; i++) {
      const p = await crypto.subtle.decrypt(
        { name: "AES-GCM", iv: nonce(i), additionalData: aad(i, i === stuecke - 1) },
        k,
        blob.subarray(i * laenge, (i + 1) * laenge),
      );
      rahmen.set(new Uint8Array(p), i * STUECK);
    }
  } catch {
    throw new DateiFehler("Die Datei konnte nicht entschlüsselt werden.");
  }
  const n = new DataView(rahmen.buffer).getUint32(0);
  if (n + 4 > rahmen.length || rahmen.subarray(4 + n).some((x) => x !== 0)) {
    throw new DateiFehler("Die Datei ist beschädigt.");
  }
  return rahmen.slice(4, 4 + n);
}

/** Validates a file reference from a decrypted message. */
export function dateiinfoLesen(o: unknown): Dateiinfo | undefined {
  if (!o || typeof o !== "object") return undefined;
  const d = o as Record<string, unknown>;
  const str = (x: unknown, max: number) => typeof x === "string" && x.length <= max;
  if (!str(d.ref, 64) || !str(d.schluessel, 64) || !str(d.hash, 64) || !str(d.name, MAX_DATEINAME) || !str(d.typ, 100)) {
    return undefined;
  }
  if (typeof d.groesse !== "number" || !Number.isInteger(d.groesse) || d.groesse <= 0 || d.groesse > MAX_DATEI) {
    return undefined;
  }
  try {
    if (ausB64(d.schluessel as string).length !== 32 || ausB64(d.hash as string).length !== 32) return undefined;
    if (ausB64(d.ref as string).length !== 32) return undefined;
  } catch {
    return undefined;
  }
  const info: Dateiinfo = {
    ref: d.ref as string,
    schluessel: d.schluessel as string,
    hash: d.hash as string,
    name: d.name as string,
    typ: d.typ as string,
    groesse: d.groesse,
  };
  if (typeof d.vorschau === "string" && d.vorschau.length <= MAX_VORSCHAU && /^data:image\/(jpeg|webp);base64,[A-Za-z0-9+/=]+$/u.test(d.vorschau)) {
    info.vorschau = d.vorschau;
  }
  return info;
}

/** Images we show inline (decoded by the browser from a local blob URL, never from the server). */
export function istBild(typ: string): boolean {
  return /^image\/(png|jpeg|gif|webp|avif)$/u.test(typ);
}

/**
 * Safe file name for display and „Speichern“: no path parts, no control characters, no
 * invisible format characters (`\p{Cf}`, e.g. U+202E that shows „gpj.exe“ as „exe.jpg“, PC-10).
 */
export function dateinameSauber(name: string): string {
  const n = name
    .replace(/\p{Cf}/gu, "")
    .replace(/[\\/:*?"<>|\u0000-\u001f\u007f-\u009f]/gu, "_")
    .replace(/^\.+/u, "")
    .trim();
  return (n || "datei").slice(0, MAX_DATEINAME);
}

/**
 * Small thumbnail of an image, made on the sender's device (DOM only). Undefined when the
 * browser cannot decode it or the result is too large for the message.
 */
export async function vorschauErstellen(datei: Blob): Promise<string | undefined> {
  if (typeof createImageBitmap !== "function" || typeof document === "undefined") return undefined;
  let bild: ImageBitmap;
  try {
    bild = await createImageBitmap(datei);
  } catch {
    return undefined;
  }
  const f = Math.min(1, VORSCHAU_KANTE / Math.max(bild.width, bild.height));
  const canvas = document.createElement("canvas");
  canvas.width = Math.max(1, Math.round(bild.width * f));
  canvas.height = Math.max(1, Math.round(bild.height * f));
  canvas.getContext("2d")?.drawImage(bild, 0, 0, canvas.width, canvas.height);
  bild.close();
  for (const q of [0.7, 0.5, 0.3]) {
    const url = canvas.toDataURL("image/jpeg", q);
    if (url.startsWith("data:image/jpeg") && url.length <= MAX_VORSCHAU) return url;
  }
  return undefined;
}
