// Result types of the crypto core (mirror of crates/kern/src/wasm.rs).

/** Own commit waiting for the server's ordering ack. */
export interface Ausgang {
  commit: Uint8Array;
  welcome: Uint8Array | null;
  epoche: number;
  /** Delivery token of the epoch this commit leads to (`neuer_token` for the server). */
  neuerToken: Uint8Array;
}

export type Empfang =
  | { art: "nachricht"; daten: Uint8Array; absender: number }
  | { art: "vorschlag" }
  | { art: "commit"; epoche: number; entfernt: boolean };

export interface Mitglied {
  index: number;
  benutzername: string;
  geraetId: Uint8Array;
  /** Device Ed25519 key (leaf signature key) from the co-signed credential. */
  geraetSchluessel: Uint8Array;
  identitaet: Uint8Array;
  /** Admin of a real group (always false in 1:1 chats and key-package info). */
  admin: boolean;
}

export interface PostfachDaten {
  epoche: number;
  id: Uint8Array;
  token: Uint8Array;
  tokenHash: Uint8Array;
}

/** Envelope content type: 1 = Welcome, 2 = contact request. */
export type UmschlagArt = 1 | 2;

export interface Geoeffnet {
  art: UmschlagArt;
  nutzlast: Uint8Array;
}

export interface Sicherheitsnummer {
  ziffern: string;
  bloecke: string[];
  qr: Uint8Array;
}

/** Hybrid proof for the server: device Ed25519 + account ML-DSA-65 (keys or signatures). */
/** Linking QR payload of a new device and its 16-byte server channel (BA-09). */
export interface Kopplungscode {
  code: Uint8Array;
  kanal: Uint8Array;
}

export interface Hybrid {
  ed25519: Uint8Array;
  mldsa: Uint8Array;
}
