# Concept – Sicherer Chat

> **Steckbrief** · Zweck: Ende-zu-Ende- und quantensicher verschlüsselter Chat mit Kontakten unter chat.marlonmagdich.de · Status: BA-20 (Tor via Arti in the core, onion service on LXC 114) in Prüfung; next native apps BA-21–BA-26 (D-25; BA-14/BA-15 verworfen) · Code: `code/` (Rust workspace `crates/kern` (OpenMLS, X-Wing) + `crates/server`, client core `crates/klient` from BA-18, apps `ios/` (BA-22) and `android/` (BA-24); PWA `web/` switched off in BA-17 (port reference, delete in a follow-up section now that BA-19 has ported it); check `bash tests/pruefen.sh` from BA-02) · Läuft auf: https://chat.marlonmagdich.de (German notice „bald als App“, imprint, privacy, API) – LXC 114 `sicherer-chat` (192.168.2.242, Docker: server + cloudflared, `/opt/sicherer-chat`) via Cloudflare tunnel `sicherer-chat`, deploy `werkstatt deployen sicherer-chat produktiv` (apps: App Store BA-23, Google Play BA-25) · Secrets: vault `lxc-sicherer-chat`, `ssh-deploy`, `cloudflare-tunnel`, `vapid`, `release-signatur`, `meldestelle` · GitHub: public repo MarlonMagDich/sicherer-chat, Apache-2.0

Full worked-out concept (German, with threat model and architecture diagram): https://claude.ai/artifact/AuBhjq6myKyfgH4N1N8KS8 (as of 2026-12-04). This file is the binding summary.

## Goal
Native iOS- und Android-Apps (SwiftUI / Jetpack Compose, mmd.studio-Stil) mit gemeinsamem Rust-Kern, Verbindung standardmäßig über Tor, in der Nachrichten hybrid (X25519 + ML-KEM) Ende-zu-Ende verschlüsselt werden, der Server nur verschlüsselte Pakete zustellt und nach Abholung löscht, Kontakte dauerhaft per Einladung, Benutzername oder QR-Code hinzugefügt werden; Gruppen bis 50 Mitglieder, Dateien bis 25 MB, Selbstlöschen 1 Tag nach Ansehen bzw. 4 Tage ungelesen.

## Principles
1. End-to-end encrypted: only the participants' devices can read messages; the operator cannot.
2. Post-quantum from day 1: no secret depends on RSA or classical ECC alone. Every key exchange is hybrid X25519 + ML-KEM-768 (X-Wing); identities hybrid Ed25519 + ML-DSA-65 (co-signature); per-message signatures Ed25519 until OpenMLS offers a hybrid signature suite (D-19). Protocol is versioned (MLS ciphersuite + own version byte; crypto agility via MLS ReInit) so a non-lattice KEM (HQC / Classic McEliece) or hybrid signatures can be added later without re-adding contacts.
3. Ephemeral: the server is a mailbox only; history lives on devices.
4. Data-minimal: no phone number, no e-mail, no address-book upload, minimal metadata.
5. No home-made crypto: standard protocol MLS (RFC 9420) via OpenMLS with libcrux primitives, in a Rust core shared by both apps; own code only composes (co-signature, envelope, padding). Security review by an AI agent team before go-live (D-18), no claim of a professional audit.
6. Native apps on one Rust core (D-25): all protocol, storage, sync and network logic in Rust (UniFFI), only UI and platform services (Secure Enclave/StrongBox, push, camera, attestation) in Swift/Kotlin.

## Background: the "RSA" news (2026-12)
RSA-2048 is not broken (no published factorisation). Record is RSA-896 (2026-09-19); RSA-1024 is considered retiring. The 2026-11-30 result actually concerned structured Module-LWE (lattice), the family behind ML-KEM; not practical for real ML-KEM parameters. Consequence: hybrid always, never a single primitive.

## Target architecture
- **Client (D-25):** native apps, German UI, mmd.studio design language. Rust core `crates/klient` (account, contacts, pairing, messaging, sync, self-destruct, one-time view, wipe, Tor) over `crates/kern`; store SQLCipher, store key wrapped several times: passphrase (Argon2id, reserve), optional emergency passphrase (decoy view + device wipe, AE-09; failed-attempt waits and optional wipe), device-bound biometric key (Secure Enclave/StrongBox), optional passkey/security key via PRF (AE-03); auto-lock wipes keys from memory. Previous PWA (BA-05–BA-11) switched off in BA-17.
- **Code integrity:** store signing, reproducible Android build with published checksums (AE-08), attestation at pairing (D-27). Former web integrity (historic): service worker pins the installed version; updates only after signature check and shown to the user; reproducible builds with published hashes; content-hashed asset names; strict CSP (no inline, no third-party, no CDN). Built in BA-10: hybrid-signed `manifest.sig.json` (`werkzeuge/release.mjs`), pinning service worker (`web/src/sw/versionen.ts`), update notice and „Versionen“ view, `build/bauen.sh` + `build/Dockerfile.build`, `tests/reproduzierbar.sh`, `tests/csp.sh`; wire format in `docs/protokoll.md`.
- **Server (small, e.g. Rust or Go):** two services only: key directory (username → device credentials and MLS key packages, 100 + one last-resort per device) and MLS delivery service (WebSocket relay that orders commits per group: the first commit for epoch n wins, later ones get `epoche_veraltet`). Stores only ciphertext; deletes once all expected devices fetched; unfetched items expire after 4 days. No IP access logs for the chat endpoint, timestamps rounded to the day.
- **Hosting:** own LXC in the Werkstatt behind the existing reverse proxy, public like marlonmagdich.de (announce container before creating it).
- **Native apps (D-21, D-22, D-25, D-28):** iOS first (BA-22/23), then Android (BA-24/25); hardening (screen protection, incognito keyboard, no cloud backup), jailbreak/root warning, emergency wipe; push via FCM (data message without content) / APNs („Neue Nachricht“); builds and uploads on GitHub Actions with credentials from the vault. iOS app (BA-22): SwiftUI on `ChatKern` (UniFFI bindings + `ChatLogik` view models), unlock with Face ID (Secure Enclave key, this device only, recommended), PRF passkey (iOS 18+) or passphrase; one-time messages; block/report in the core (`klient/src/melden.rs`); UI tests on simulators in CI against a local test server.
- **Tor (D-26, BA-20):** Arti 0.49 in the core (`klient/src/netz/tor.rs`, plain HTTP/WS inside Tor to `<onion>:80`), default on via `Wahl` transport (`netz.json` per device; direct only after the setting is off or „Ohne Tor verbinden“ is confirmed for one run; server default flag `CHAT_TOR_STANDARD` at `GET /api/app`); `tor` container on LXC 114 → server listener `CHAT_ONION_ADRESSE` :8081 (no client IP), key derived from vault entry `tor-onion` (`scripts/tor-onion.sh`, address `zq3t42sqseby7yya6yag4jkbx3w2dbkuvlwfxwslgs6tebhsemizvvad.onion`); onion rate limits per hashed device/invite/ticket + shared onion bucket; relay ping 30 s / dead 75 s, Arti dormant in background, `geweckt()` for push; push via Apple/Google still reveals timing (AE-13, `tor_texte().push_hinweis`).
- **Hosting detail (D-11):** Cloudflare tunnel; Cloudflare sees client IPs, timing and serves the first-load code, but never plaintext. Accepted metadata observer, mitigated by sender-less padded deposits (R-10) and pinned, signed web code (R-14).
- **Old Secure Chat** (marlonmagdich.de/secure-chat, project mmd-studio) is to be retired once this chat is complete (D-13); independent, no migration; the retirement itself happens in mmd-studio.

## Tech stack (D-14, D-15, D-19, D-20, D-23)
- `code/crates/kern` (Rust → wasm via wasm-bindgen/wasm-pack → `code/web/src/kern/`): `openmls =0.10.0-rc.1` with `openmls_libcrux_crypto` (feature `draft-ietf-mls-pq-ciphersuites`; on wasm feature `js` of `openmls`), runs in a Web Worker (`web/src/kern/worker.ts`, typed client `web/src/kern/index.ts`); wire format v1 in `docs/protokoll.md`, ciphersuite 0x004E `MLS_128_MLKEM768X25519_AES256GCM_SHA384_Ed25519`; go-live on the rc pin accepted (D-24); stable 0.10.x switch in its own section once released. Own thin layer: credential = username + device id + Ed25519 key + ML-DSA-65 key with co-signature (libcrux-ml-dsa); version byte; padding buckets; Welcome/contact-request envelope as HPKE X-Wing to a device inbox; safety number over both accounts' Ed25519 + ML-DSA-65 identity keys.
- MLS design: every chat is an MLS group whose leaves are devices (1:1 = 2 accounts, groups ≤ 50 accounts); random 32-byte group ids; messages as PrivateMessage (sender data encrypted), deposited without sender identity; group mailbox id and delivery tokens derived from the MLS exporter secret per epoch; any member sends an Update commit after 7 days or 100 own messages (post-compromise security); pending commits merge only after the server's ordering ack; own devices sync through an own „Konto-Gruppe“.
- `code/crates/server` (Rust): axum + tokio, WebSocket relay with per-group commit ordering, SQLite (rusqlite), blob directory, expiry task, push providers (Web Push, later FCM/APNs); reuses `kern` types for the wire format only (no decryption).
- Server secrets come from the vault at start, never from files in the repo: Web Push VAPID key = access entry `vapid` (field `privat` → env `CHAT_VAPID_PRIVAT`, public key derived; `oeffentlich` is stored for reference); push stays off without it. Release signing key = access entry `release-signatur` (field `privat` secret, 64-byte hybrid Ed25519 + ML-DSA-65 seeds, base64; `fingerabdruck` = SHA-256 of the public key); only `werkzeuge/release.mjs` reads it via `RELEASE_GEHEIM`, the public key is compiled in (`web/src/release-schluessel.ts`).
- `code/web` (off since BA-17, read-only port reference): Vite + TypeScript + Svelte 5 PWA, content-hashed asset names, strict CSP, IndexedDB encrypted with an Argon2id-derived key, German UI in mmd.studio look.
- Checks: `code/tests/pruefen.sh` (cargo fmt/clippy incl. wasm32/test, kern wasm under node, `cargo audit`, `cargo deny` with `code/deny.toml`, UniFFI Swift+Kotlin smoke test `build/bindungen_pruefen.sh` (needs `swiftlang` and Kotlin/JNA/coroutines in `~/werkzeuge/kotlin`); npm/web steps dropped in BA-17). Werkstatt host: Rust via rustup in the user home; no Docker – images build on the LXC.
- `code/crates/klient` (BA-18): client core with UniFFI 0.33 (proc-macro, tokio; exported object `Klient`, platform callbacks `Plattformschluessel`/`Passkeys`/`Beobachter`), SQLCipher store (`rusqlite 0.41` + vendored OpenSSL; pinned by the openmls rc) with the store key wrapped per factor in `huellen.json`, reqwest/tokio-tungstenite over rustls with the OS trust store behind a `Transport` trait; Arti from BA-20; bindings via `build/bindings.sh`; `code/ios` SwiftUI app (BA-22), `code/android` Compose app (BA-24). `code/app` (Capacitor) removed in BA-17.
- License Apache-2.0 (D-17), source public on GitHub (lets anyone verify published build hashes). History: libsignal + AGPL-3.0 (D-10) was planned and spiked in BA-02 T02, superseded by D-15/D-17.

## Scope (v1)
| ID | Requirement | BA |
|---|---|---|
| R-01 | Registration only with a one-time invite code from an existing user; a server switch can later open registration to everyone | 04, 05 |
| R-02 | Account = username + local passphrase; no phone/e-mail; server knows only username and public keys | 04, 05 |
| R-03 | Add contact by in-person QR (immediately verified), exact username (contact request, accept/decline, no search/directory listing) or short-lived invite code (24 h); contacts persist | 06 |
| R-04 | Safety number (fingerprint over both accounts' Ed25519 + ML-DSA-65 identity keys, digits + QR) per contact; visible states verified / unverified / key changed; key change pauses the chat until acknowledged (re-verify for verified contacts) | 03, 06 |
| R-05 | 1:1 messaging as a 2-member MLS group with the X-Wing suite (D-19); forward secrecy via MLS epochs, post-compromise recovery via Update commits (7 days / 100 messages) | 03, 07 |
| R-06 | Groups up to 50 members as native MLS groups (add/remove/leave by commit, server orders commits per group); removed members cannot read new epochs | 03, 04, 08 |
| R-07 | Images and files up to 25 MB: encrypted client-side with a random key, key sent inside the message, blob deleted after all recipients fetched or after 4 days; no server-side previews | 04, 08 |
| R-08 | Self-destruct: default 1 day after viewing, 4 days if never viewed; default and per-chat values changeable; setting travels encrypted, every device deletes itself | 07 |
| R-09 | Server deletes delivered items immediately and undelivered ones after 4 days | 04 |
| R-10 | Metadata: MLS PrivateMessage (encrypted sender data) deposited without sender identity, random group ids and exporter-derived mailbox tokens, Welcome via sender-less X-Wing envelope, contact list only on devices, padding to fixed block sizes | 03, 04, 06, 07 |
| R-11 | Multi-device: link a further device via QR from an existing one; per-device keys; contacts/settings synced end-to-end | 09 |
| R-12 | Push notification without content ("Neue Nachricht"): Web Push, FCM data message, APNs (D-22) | 09, 14, 15 |
| R-13 | No link previews | 07 |
| R-14 | Code integrity: store signing, reproducible Android build with published checksums, attestation (web measures historic) | 02, 10, 25 |
| R-15 | UI in German, mmd.studio style, works on 390×844 and 1280×800 | 02, 05–09, 11 |
| R-16 | Deploy at chat.marlonmagdich.de via own LXC behind reverse proxy (Cloudflare tunnel, D-11) | 11 |
| R-17 | Android app (Jetpack Compose) in Google Play: StrongBox/Keystore keys, FCM push without content, German listing, report/block, account deletion, closed test | 24, 25 |
| R-18 | iOS app (SwiftUI) in the App Store: Secure Enclave keys, APNs push without content, export compliance, App Review requirements | 21, 22, 23 |
| R-19 | AI agent security review before go-live (threat model, protocol, server, web, supply chain); kritisch/hoch fixed, rest fixed or accepted; no claim of a professional audit (D-08, D-18) | 13 |
| R-20 | Rust client core `crates/klient` with UniFFI bindings; web client switched off (D-25) | 17, 18, 19 |
| R-21 | Imprint and privacy policy (modelled on marlonmagdich.de), linked from registration and settings (AE-01) | 16 |
| R-22 | Guided registration: notification question, home-screen guide, usage notes, generated 12-word passphrase with ≥2 recall questions (new accounts), tutorial afterwards (AE-01) | 16 |
| R-23 | Revoke open registration invites; copy invite/contact link directly (AE-02) | 16 |
| R-24 | Unlock by Face ID (device-bound key) or passkey/security key (PRF), passphrase as reserve, storage notes, adjustable auto-lock (AE-03) | 18, 22, 24 |
| R-25 | One-time view for text, images, files in 1:1 and groups; deleted after closing on all own devices; honest screenshot note (AE-04) | 19, 22, 24 |
| R-26 | Attestation at pairing, unattested devices refused; contacts see „App (geprüft)“ / „Gerät mit Warnung“; jailbreak/root warning (AE-05–AE-07, D-27) | 21, 22–25 |
| R-27 | App hardening: screen protection, incognito keyboard, no cloud backup, reproducible builds (AE-08) | 23, 25 |
| R-28 | Emergency wipe: duress passphrase, wipe after failed attempts, signed remote removal/wipe (AE-09) | 19, 21 |
| R-29 | Tor built in, default on, no silent fallback (AE-10, AE-15, D-26) | 20 |
| R-30 | Store and legal duties (AE-11); audit package and AI re-review of the new client (AE-12, AE-14) | 23, 25, 26 |

## Out of scope
- No server-side history, no cloud backup, no recovery of a forgotten passphrase.
- Dummy traffic, desktop apps, web client (later options).
- No external professional security audit for now (D-08; AI review instead, D-18); the product must not call itself "geprüft sicher" / "100 % sicher" until one has happened.
- Protection against malware on the device, screenshots, or a partner who leaks content (mitigated, not prevented: AE-05 warnings, AE-08 screen protection).
