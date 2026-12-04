// Key setup of this device. The account identity (Ed25519 + ML-DSA-65) and the co-signed
// device credential are created by the crypto worker (`neu`, see konto.ts); this module keeps
// the device's MLS key packages on the server: 100 + one last-resort package, refilled to 100
// as soon as fewer than 20 are left or the last-resort package is missing.
//
// Private keys of generated packages live in the worker's MLS storage, so the state is saved
// *before* the upload: a crash in between leaves unused private keys, never uploaded
// packages without keys.
import type { Api, Schluesselstatus } from "./api";
import type { KernZugriff } from "./konto";

export const ZIEL = 100;
export const NACHFUELLEN_UNTER = 20;

/** Tops the device's key packages up to [`ZIEL`]; returns how many were uploaded. */
export async function auffuellen(
  api: Api,
  k: KernZugriff,
  speichern: () => Promise<void>,
  status?: Schluesselstatus,
): Promise<number> {
  const s = status ?? (await api.schluesselStatus());
  if (s.schluesselpakete >= NACHFUELLEN_UNTER && s.reserve) return 0;
  const anzahl = s.schluesselpakete < NACHFUELLEN_UNTER ? ZIEL - s.schluesselpakete : 0;
  const pakete = anzahl > 0 ? await k.rufen("schluesselpakete", anzahl) : [];
  const reserve = s.reserve ? undefined : await k.rufen("letzteZuflucht");
  await speichern();
  await api.schluesselHochladen(pakete, reserve);
  return pakete.length;
}
