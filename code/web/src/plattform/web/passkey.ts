// Passkey unlock of the web client (AE-23): WebAuthn with the PRF extension. The authenticator
// (Face ID, Touch ID, Windows Hello, security key) derives 32 secret bytes from the credential
// and our random salt; they wrap the data key like the passphrase KEK does
// (schluesselablage.ts). The server is not involved, so the challenge is only a formality.
import { zufall } from "../../lib/bytes";
import type { Passkey, PasskeyDaten } from "../typen";

/** Shown in the system dialog and the password manager; never the username (may be synced). */
const NAME = "mmd. chat";

function prfErgebnis(c: Credential | null): { an: boolean; geheimnis?: Uint8Array } {
  const prf = (c as PublicKeyCredential | null)?.getClientExtensionResults().prf;
  const roh = prf?.results?.first;
  if (!roh) return { an: prf?.enabled === true };
  const b = ArrayBuffer.isView(roh) ? new Uint8Array(roh.buffer, roh.byteOffset, roh.byteLength) : new Uint8Array(roh);
  return { an: true, geheimnis: Uint8Array.from(b) };
}

export class WebPasskey implements Passkey {
  async verfuegbar(): Promise<boolean> {
    if (typeof PublicKeyCredential === "undefined" || !globalThis.isSecureContext) return false;
    // Hosts without a name (IP address) cannot have passkeys.
    if (/^[\d.]+$|:/u.test(location.hostname)) return false;
    return PublicKeyCredential.isUserVerifyingPlatformAuthenticatorAvailable().catch(() => false);
  }

  async anlegen(): Promise<{ daten: PasskeyDaten; geheimnis: Uint8Array } | undefined> {
    const salz = zufall(32);
    const c = await navigator.credentials.create({
      publicKey: {
        rp: { name: NAME, id: location.hostname },
        user: { id: zufall(16) as BufferSource, name: NAME, displayName: NAME },
        challenge: zufall(32) as BufferSource,
        pubKeyCredParams: [
          { type: "public-key", alg: -7 },
          { type: "public-key", alg: -257 },
        ],
        authenticatorSelection: { residentKey: "preferred", userVerification: "required" },
        extensions: { prf: { eval: { first: salz as BufferSource } } },
      },
    });
    const { an, geheimnis } = prfErgebnis(c);
    if (!c || !an) return undefined;
    const daten = { id: new Uint8Array((c as PublicKeyCredential).rawId), salz };
    // Many authenticators only confirm PRF here and evaluate it on the first use.
    const g = geheimnis ?? (await this.abfragen(daten));
    return g && { daten, geheimnis: g };
  }

  async abfragen(d: PasskeyDaten, signal?: AbortSignal): Promise<Uint8Array | undefined> {
    const c = await navigator.credentials.get({
      signal,
      publicKey: {
        rpId: location.hostname,
        challenge: zufall(32) as BufferSource,
        allowCredentials: [{ type: "public-key", id: d.id as BufferSource }],
        userVerification: "required",
        extensions: { prf: { eval: { first: d.salz as BufferSource } } },
      },
    });
    return prfErgebnis(c).geheimnis;
  }
}
