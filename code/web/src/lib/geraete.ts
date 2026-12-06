// Device linking (BA-09, R-11): QR payload and waiting helpers. The flows live in `Konto`
// (`kopplungStarten` / `kopplungAbschliessen` on the new device, `geraetKoppeln` on the existing
// one); the crypto (ephemeral X-Wing key, co-signed credential, sealed package) in kern
// `kopplung.rs`.
//
// 1. New device: kern creates the ephemeral key, its device key and a channel; shows the QR.
// 2. Existing device: scans, fetches a one-time server ticket, seals account identity, the
//    co-signed credential and the sync snapshot (ticket, Konto-Gruppe, sync items) to the QR
//    key and stores the envelope on the channel (`PUT /api/kopplung/{kanal}`).
// 3. New device: fetches it (polling), registers with the ticket (`POST /api/geraete`), sets
//    its passphrase, uploads key packages and applies the snapshot.
// 4. Existing device: waits until the new device is listed, then adds it to every chat
//    (Konto-Gruppe first); the new device joins each from its Welcome.
import { ausB64, b64 } from "./bytes";

/** Prefix of the linking QR (`<prefix><base64url kern Kopplungscode>`). */
export const KOPPLUNG_PRAEFIX = "SCGERAET1:";
/** The server keeps a linking package for 10 minutes. */
export const KOPPLUNG_MS = 10 * 60 * 1000;
export const ABFRAGE_MS = 2000;

export function kopplungQrKodieren(code: Uint8Array): string {
  return KOPPLUNG_PRAEFIX + b64(code);
}

/** Kern `Kopplungscode` and its 16-byte channel; undefined if not a linking QR. */
export function kopplungQrLesen(text: string): { code: Uint8Array; kanal: Uint8Array } | undefined {
  const t = text.trim();
  if (!t.startsWith(KOPPLUNG_PRAEFIX)) return undefined;
  let code: Uint8Array;
  try {
    code = ausB64(t.slice(KOPPLUNG_PRAEFIX.length));
  } catch {
    return undefined;
  }
  // TLS layout: u8 version = 1 ‖ [16] channel ‖ … (checked fully by the kern).
  if (code.length < 17 + 33 || code[0] !== 1) return undefined;
  return { code, kanal: code.slice(1, 17) };
}

/** Waits `ms`; rejects with an `AbortError` when `signal` fires. */
export function warten(ms: number, signal?: AbortSignal): Promise<void> {
  return new Promise((ok, fehler) => {
    if (signal?.aborted) return fehler(new DOMException("abgebrochen", "AbortError"));
    const t = setTimeout(() => {
      signal?.removeEventListener("abort", ab);
      ok();
    }, ms);
    const ab = () => {
      clearTimeout(t);
      fehler(new DOMException("abgebrochen", "AbortError"));
    };
    signal?.addEventListener("abort", ab, { once: true });
  });
}

/** Calls `f` every `intervall` ms until it returns a value or `bis` ms passed (then undefined). */
export async function abfragen<T>(
  f: () => Promise<T | undefined>,
  o: { intervall?: number; bis?: number; signal?: AbortSignal; jetzt?: () => number } = {},
): Promise<T | undefined> {
  const jetzt = o.jetzt ?? (() => Date.now());
  const ende = jetzt() + (o.bis ?? KOPPLUNG_MS);
  for (;;) {
    const v = await f().catch((e: unknown) => {
      if (e instanceof DOMException && e.name === "AbortError") throw e;
      return undefined;
    });
    if (v !== undefined) return v;
    if (jetzt() >= ende) return undefined;
    await warten(o.intervall ?? ABFRAGE_MS, o.signal);
  }
}

/** Errors of the linking flow shown to the user (German). */
export class KopplungsFehler extends Error {
  override name = "KopplungsFehler";
}
