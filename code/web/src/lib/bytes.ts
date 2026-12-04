// Byte helpers: base64url without padding (the server's wire encoding), random bytes, wiping.

export function b64(daten: Uint8Array): string {
  let s = "";
  for (const b of daten) s += String.fromCharCode(b);
  return btoa(s).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
}

export function ausB64(text: string): Uint8Array {
  const s = atob(text.replace(/-/g, "+").replace(/_/g, "/"));
  const r = new Uint8Array(s.length);
  for (let i = 0; i < s.length; i++) r[i] = s.charCodeAt(i);
  return r;
}

export function zufall(laenge: number): Uint8Array {
  return crypto.getRandomValues(new Uint8Array(laenge));
}

/** Overwrites secret bytes once they are no longer needed. */
export function wischen(...daten: (Uint8Array | undefined)[]): void {
  for (const d of daten) d?.fill(0);
}

export async function sha256(daten: Uint8Array): Promise<Uint8Array> {
  return new Uint8Array(await crypto.subtle.digest("SHA-256", daten as BufferSource));
}
