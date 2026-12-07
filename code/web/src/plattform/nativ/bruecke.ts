// Bridge to the app's own native plugins (code/app/android/…/plugins). Capacitor's
// `registerPlugin` only builds a proxy; calls go to the native side of the app shell.
import { registerPlugin } from "@capacitor/core";

/** Android Keystore / iOS Keychain sealing of small blobs (base64 in, base64 out). */
export interface SchluesselablagePlugin {
  /** Encrypts with a non-exportable device key (AES-256-GCM, created on first use). */
  versiegeln(o: { daten: string }): Promise<{ daten: string }>;
  /** Decrypts a blob from `versiegeln`; rejects if the device key is gone or the blob was changed. */
  oeffnen(o: { daten: string }): Promise<{ daten: string }>;
  /** Deletes the device key (account deletion). */
  vergessen(): Promise<void>;
}

/** Screen protection (FLAG_SECURE) of the app window; the choice is kept on the device. */
export interface BildschirmPlugin {
  schutz(o: { an: boolean }): Promise<void>;
  stand(): Promise<{ an: boolean }>;
}

export const schluesselablagePlugin = registerPlugin<SchluesselablagePlugin>("Schluesselablage");
export const bildschirmPlugin = registerPlugin<BildschirmPlugin>("Bildschirm");

export function zuB64(b: Uint8Array): string {
  let s = "";
  for (let i = 0; i < b.length; i += 0x8000) s += String.fromCharCode(...b.subarray(i, i + 0x8000));
  return btoa(s);
}

export function ausB64(s: string): Uint8Array<ArrayBuffer> {
  const r = atob(s);
  const b = new Uint8Array(r.length);
  for (let i = 0; i < r.length; i++) b[i] = r.charCodeAt(i);
  return b;
}
