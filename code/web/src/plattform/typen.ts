// Platform interfaces (D-16, R-20). Everything that differs between the web build and the
// Capacitor apps (BA-14/15) sits behind these; the rest of the code base never touches
// IndexedDB, key wrapping, push or the camera directly.

/** Key-value byte store in named areas. Values are opaque (encrypted by `lib/speicher.ts`). */
export interface Speicher {
  lesen(bereich: Bereich, schluessel: string): Promise<Uint8Array | undefined>;
  schreiben(bereich: Bereich, schluessel: string, wert: Uint8Array): Promise<void>;
  entfernen(bereich: Bereich, schluessel: string): Promise<void>;
  /** All keys of an area. */
  schluessel(bereich: Bereich): Promise<string[]>;
  /** Deletes everything this app stored on the device. */
  leeren(): Promise<void>;
}

/** `daten`: encrypted records; `ablage`: wrapped data key and its parameters. */
export type Bereich = "daten" | "ablage";

/** Parameters of the passphrase key derivation stored next to the wrapped key. */
export interface Ableitung {
  salz: Uint8Array;
  speicherKib: number;
  durchlaeufe: number;
}

/**
 * Holds the data key, wrapped with a key-encryption key (KEK) derived from the passphrase.
 * The unwrapped data key is a non-extractable AES-GCM `CryptoKey`; raw key bytes never leave
 * the implementation. All KEK inputs are zeroised by the implementation after use.
 */
export interface Schluesselablage {
  /** Whether a wrapped data key exists on this device. */
  vorhanden(): Promise<boolean>;
  /** Derivation parameters of the stored wrapped key. */
  ableitung(): Promise<Ableitung | undefined>;
  /** Creates a fresh data key, stores it wrapped under `kek`; returns the usable key. */
  einrichten(kek: Uint8Array, ableitung: Ableitung): Promise<CryptoKey>;
  /** Unwraps the data key; `undefined` for a wrong KEK. */
  entsperren(kek: Uint8Array): Promise<CryptoKey | undefined>;
  /** Re-wraps the data key from `alt` to `neu` (passphrase change); false for a wrong `alt`. */
  umschluesseln(alt: Uint8Array, neu: Uint8Array, ableitung: Ableitung): Promise<boolean>;
  /** Removes the wrapped key (account deletion), with the passkey copy. */
  loeschen(): Promise<void>;
  /**
   * Second wrapper of the same data key under the passkey's PRF secret (AE-23). `kek` is the
   * passphrase KEK; false if it is wrong. A passphrase change leaves this wrapper valid.
   */
  passkeyEinrichten(kek: Uint8Array, geheimnis: Uint8Array, daten: PasskeyDaten): Promise<boolean>;
  /** Credential id and salt of the passkey set up on this device. */
  passkeyDaten(): Promise<PasskeyDaten | undefined>;
  /** Unwraps the data key with the PRF secret; `undefined` if it does not fit. */
  passkeyEntsperren(geheimnis: Uint8Array): Promise<CryptoKey | undefined>;
  passkeyLoeschen(): Promise<void>;
}

/** Credential id and PRF salt of a passkey (not secret). */
export interface PasskeyDaten {
  id: Uint8Array;
  salz: Uint8Array;
}

/** Passkeys with a PRF secret (web only; the apps have their own biometric unlock). */
export interface Passkey {
  verfuegbar(): Promise<boolean>;
  /** Creates a passkey (system dialog); undefined if the authenticator has no PRF. */
  anlegen(): Promise<{ daten: PasskeyDaten; geheimnis: Uint8Array } | undefined>;
  /** Asks for the passkey (system dialog) and returns its 32 secret bytes. */
  abfragen(d: PasskeyDaten, signal?: AbortSignal): Promise<Uint8Array | undefined>;
}

/** A push subscription as the server stores it: provider and opaque target. */
export interface PushAbo {
  /** `webpush` (now), `fcm` / `apns` (apps, BA-14/15). */
  art: string;
  /** Web Push endpoint URL or native device token. */
  ziel: string;
}

/** Push subscription; payload-free by design (D-22). */
export interface Push {
  /** Provider this implementation subscribes with (`webpush`, `fcm`, `apns`). */
  readonly art: string;
  verfuegbar(): boolean;
  /** Current permission: granted, denied or not asked yet. */
  erlaubnis(): "erlaubt" | "verweigert" | "offen";
  /** Asks for permission only (no subscription); used before an account exists (BA-16). */
  erlaubnisAnfragen(): Promise<"erlaubt" | "verweigert" | "offen">;
  /**
   * Asks for permission if needed and subscribes; null if refused. `serverSchluessel` is the
   * VAPID key (Web Push only; native providers ignore it).
   */
  abonnieren(serverSchluessel: Uint8Array<ArrayBuffer>): Promise<PushAbo | null>;
  abbestellen(): Promise<void>;
}

/** QR scanning (BarcodeDetector where available, bundled decoder otherwise). */
export interface Kamera {
  /** Whether a camera can be opened (QR from an image works everywhere). */
  verfuegbar(): boolean;
  /** Starts the rear camera into `video`; returns a function that stops it. */
  oeffnen(video: HTMLVideoElement): Promise<() => void>;
  /** Reads one QR code from the current video frame; null if none was recognised. */
  qrLesen(quelle: HTMLVideoElement): Promise<string | null>;
  /** Reads one QR code from an image file (photo, screenshot); null if none was recognised. */
  qrAusBild(bild: Blob): Promise<string | null>;
  /**
   * Native apps: opens the system scanner and returns one QR text (null if cancelled). When
   * present, the UI uses it instead of `oeffnen`/`qrLesen`; it counts as a live camera scan.
   */
  scannen?(): Promise<string | null>;
}

/**
 * Version-pinning worker (BA-10, PC-11): the web service worker; native apps have none (store
 * signing), their implementation reports `verfuegbar() === false`.
 */
export interface Arbeiter {
  verfuegbar(): boolean;
  /** Registers the worker script (no-op when unavailable). */
  registrieren(): void;
  /** Sends one request to the active worker and waits for its single answer. */
  auftrag<T>(nachricht: unknown): Promise<T>;
  /** Messages the worker sends on its own (notification tap, AE-23); returns the unsubscribe. */
  beiNachricht(f: (daten: unknown) => void): () => void;
}

/** Screen protection (apps): hides the window from screenshots, recordings and the app switcher. */
export interface Bildschirmschutz {
  an(): Promise<boolean>;
  setzen(an: boolean): Promise<void>;
}

export interface Plattform {
  art: "web" | "nativ";
  /** Apps only; stored on the device, active from app start (before unlock). */
  bildschirm?: Bildschirmschutz;
  speicher: Speicher;
  schluesselablage: Schluesselablage;
  passkey?: Passkey;
  push: Push;
  kamera: Kamera;
  arbeiter: Arbeiter;
}
