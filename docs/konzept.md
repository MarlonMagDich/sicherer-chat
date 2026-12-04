# Concept – Sicherer Chat

> **Steckbrief** · Zweck: Ende-zu-Ende- und quantensicher verschlüsselter Chat mit Kontakten unter chat.marlonmagdich.de · Status: BA-01 von 11 (Prüfung) · Code: `code/` (Rust workspace `crates/kern` + `crates/server`, PWA `web/`; check `bash tests/pruefen.sh` from BA-02) · Läuft auf: – (BA-11: own LXC, Cloudflare tunnel) · Secrets: – · GitHub: public repo, AGPL-3.0 (planned, BA-02)

Full worked-out concept (German, with threat model and architecture diagram): https://claude.ai/artifact/AuBhjq6myKyfgH4N1N8KS8 (as of 2026-12-04). This file is the binding summary.

## Goal
Web-App (PWA) im mmd.studio-Stil, in der Nachrichten hybrid (X25519 + ML-KEM) Ende-zu-Ende verschlüsselt werden, der Server nur verschlüsselte Pakete zustellt und nach Abholung löscht, Kontakte dauerhaft per Einladung, Benutzername oder QR-Code hinzugefügt werden; Gruppen bis 50 Mitglieder, Dateien bis 25 MB, Selbstlöschen 1 Tag nach Ansehen bzw. 4 Tage ungelesen.

## Principles
1. End-to-end encrypted: only the participants' devices can read messages; the operator cannot.
2. Post-quantum from day 1: no secret depends on RSA or classical ECC alone. Every key is hybrid X25519 + ML-KEM-768; signatures hybrid Ed25519 + ML-DSA. Protocol is versioned (crypto agility) so a non-lattice KEM (HQC / Classic McEliece) can be added later without re-adding contacts.
3. Ephemeral: the server is a mailbox only; history lives on devices.
4. Data-minimal: no phone number, no e-mail, no address-book upload, minimal metadata.
5. No home-made crypto: audited open libraries only (libsignal-style PQXDH + Triple Ratchet / SPQR, or equivalent vetted building blocks compiled to WebAssembly).

## Background: the "RSA" news (2026-12)
RSA-2048 is not broken (no published factorisation). Record is RSA-896 (2026-09-19); RSA-1024 is considered retiring. The 2026-11-30 result actually concerned structured Module-LWE (lattice), the family behind ML-KEM; not practical for real ML-KEM parameters. Consequence: hybrid always, never a single primitive.

## Target architecture
- **Client:** installable PWA at `chat.marlonmagdich.de`, German UI, mmd.studio design language (reuse from `vokabeltrainer` / marlonmagdich.de). Keys non-extractable, local store (IndexedDB) encrypted with a passphrase. Crypto in WebAssembly from a vetted library.
- **Web-code integrity:** service worker pins the installed version; updates only after signature check and shown to the user; reproducible builds with published hashes; content-hashed asset names; strict CSP (no inline, no third-party, no CDN).
- **Server (small, e.g. Rust or Go):** two services only: key directory (username → public keys/prekeys) and mailbox relay (WebSocket delivery). Stores only ciphertext; deletes on fetch; unfetched items expire after 4 days. No IP access logs for the chat endpoint, timestamps rounded to the day.
- **Hosting:** own LXC in the Werkstatt behind the existing reverse proxy, public like marlonmagdich.de (announce container before creating it).
- **Native apps** (Tauri/Capacitor) later from the same code; not in v1.
- **Hosting detail (D-11):** Cloudflare tunnel; Cloudflare sees client IPs, timing and serves the first-load code, but never plaintext. Accepted metadata observer, mitigated by sealed sender/padding (R-10) and pinned, signed web code (R-14).
- **Old Secure Chat** (marlonmagdich.de/secure-chat, project mmd-studio) is to be retired once this chat is complete (D-13); independent, no migration; the retirement itself happens in mmd-studio.

## Tech stack (D-10, D-14)
- `code/crates/kern` (Rust → wasm via wasm-bindgen/wasm-pack → `code/web/src/kern/`): libsignal-protocol (PQXDH, Triple Ratchet with SPQR) as protocol core; own thin hybrid layer from vetted crates: ML-DSA-65 co-signature on identity and prekey bundles (libcrux), outer sealed-sender envelope as HPKE with X-Wing (X25519 + ML-KEM-768, libcrux), versioned wire format, padding buckets, safety number over both identity keys. Fallback if libsignal does not build for wasm32 (BA-02 gate): same layer on libcrux/dalek primitives following Signal's published specs.
- `code/crates/server` (Rust): axum + tokio, WebSocket relay, SQLite (rusqlite), blob directory, expiry task; reuses `kern` types for the wire format only (no decryption).
- `code/web`: Vite + TypeScript + Svelte 5 PWA, content-hashed asset names, strict CSP, IndexedDB encrypted with an Argon2id-derived key, German UI in mmd.studio look.
- Checks: `code/tests/pruefen.sh` (cargo fmt/clippy/test, wasm build, npm test, web build). Werkstatt host: Rust via rustup in the user home; no Docker – images build on the LXC.
- License AGPL-3.0, source public on GitHub (required by libsignal; lets anyone verify published build hashes).

## Scope (v1)
| ID | Requirement | BA |
|---|---|---|
| R-01 | Registration only with a one-time invite code from an existing user; a server switch can later open registration to everyone | 04, 05 |
| R-02 | Account = username + local passphrase; no phone/e-mail; server knows only username and public keys | 04, 05 |
| R-03 | Add contact by in-person QR (immediately verified), exact username (contact request, accept/decline, no search/directory listing) or short-lived invite code (24 h); contacts persist | 06 |
| R-04 | Safety number (fingerprint of both keys, digits + QR) per contact; visible states verified / unverified / key changed; key change pauses the chat until acknowledged (re-verify for verified contacts) | 03, 06 |
| R-05 | 1:1 messaging: PQXDH-style hybrid handshake + per-message ratchet with hybrid PQ ratchet (Triple-Ratchet approach); forward secrecy and post-compromise recovery | 03, 07 |
| R-06 | Groups up to 50 members as pairwise sessions (each group message encrypted per member); no MLS in v1 | 08 |
| R-07 | Images and files up to 25 MB: encrypted client-side with a random key, key sent inside the message, blob deleted after all recipients fetched or after 4 days; no server-side previews | 04, 08 |
| R-08 | Self-destruct: default 1 day after viewing, 4 days if never viewed; default and per-chat values changeable; setting travels encrypted, every device deletes itself | 07 |
| R-09 | Server deletes delivered items immediately and undelivered ones after 4 days | 04 |
| R-10 | Metadata: sealed sender, random mailbox IDs per contact relationship, contact list only on devices, padding to fixed block sizes | 03, 04, 06, 07 |
| R-11 | Multi-device: link a further device via QR from an existing one; per-device keys; contacts/settings synced end-to-end | 09 |
| R-12 | Push notification without content ("Neue Nachricht") | 09 |
| R-13 | No link previews | 07 |
| R-14 | Web-code integrity measures as in Target architecture (pinned SW, signed updates, published hashes, strict CSP) | 02 (CSP), 10 |
| R-15 | UI in German, mmd.studio style, works on 390×844 and 1280×800 | 02, 05–09, 11 |
| R-16 | Deploy at chat.marlonmagdich.de via own LXC behind reverse proxy (Cloudflare tunnel, D-11) | 11 |

## Out of scope
- No server-side history, no cloud backup, no recovery of a forgotten passphrase.
- Native apps, Tor access, dummy traffic, MLS groups (later options).
- No external security audit for now (decision D-08); the product must not call itself "geprüft sicher" / "100 % sicher" until one has happened.
- Protection against malware on the device, screenshots, or a partner who leaks content.
