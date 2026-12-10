# Threat model – Sicherer Chat (BA-13 T02)

Basis for the AI agent security review (D-18). Scope: protocol v1 (`docs/protokoll.md`), `code/crates/kern`, `code/crates/server`, `code/web`, build/release path (BA-10) and the planned deployment (BA-11: LXC behind a Cloudflare tunnel, D-11). BA-17 update: the web client is off (D-25); clients are native apps with a Rust core (`crates/klient`, UniFFI), Tor via Arti to an onion service (D-26) and attestation at pairing (D-27). Web-only rows (A6, B-10, B-11, `/sw.js` risk) are historic; B-26–B-30 and §6 cover the native architecture. Requirements R-xx from `docs/konzept.md`.

## 1. Assets

| ID | Asset | Where it lives | Protection goal |
|---|---|---|---|
| A1 | Message and file content, file names, previews | devices (IndexedDB, encrypted); server only as MLS PrivateMessage / AES-GCM blob | confidentiality, integrity (R-05, R-07) |
| A2 | Account identity secrets (Ed25519 + ML-DSA-65 seeds), device leaf keys, inbox X-Wing key, MLS group state | devices, encrypted with an Argon2id key from the passphrase; linking package (BA-09) | confidentiality; loss = impersonation |
| A3 | Social graph: who talks to whom, contact list, group membership, group names | devices only; server sees random group/mailbox ids | metadata minimisation (R-10) |
| A4 | Authenticity of contacts: safety number, key-change state | devices | detect MITM / key substitution (R-04) |
| A5 | Usernames, device lists, key packages, invite codes, delivery tokens | server DB | integrity, no enumeration (R-01–R-03) |
| A6 | Web code actually executed (JS, wasm, SW) | server `dist`, browser cache, pinned SW | integrity (R-14) |
| A7 | Release signing key (`release-signatur`), VAPID key (`vapid`) | vault, server env | confidentiality |
| A8 | Service availability (mailboxes, blobs, registration) | server, disk | availability within limits |
| A9 | Self-destruct guarantees (deletion on device and server) | devices, server expiry task | data not retained beyond R-08/R-09 |

## 2. Attackers

| ID | Attacker | Capabilities | Out of reach (assumption) |
|---|---|---|---|
| T-OP | Operator / compromised server | full DB, logs, blob dir, can drop, delay, reorder, replay, inject any deposit; serves arbitrary web code and `/sw.js`; answers key directory requests with own keys | device secrets; MLS/HPKE keys; release signing key if the server alone is compromised |
| T-CF | Cloudflare (TLS terminates at the tunnel); with Tor on (D-26) only for connections that fell back after confirmation | everything the server sees on the wire: IPs, timing, sizes, cleartext HTTP incl. API paths, tokens in requests, first-load web code (can modify it like T-OP) | content inside MLS/HPKE |
| T-NET | Network attacker between client and Cloudflare | passive traffic analysis, active TLS stripping attempts, DNS | content (TLS + E2E); HSTS assumed |
| T-MC | Malicious contact | holds a valid account and is a member of shared groups; sends arbitrary MLS messages, malformed frames, huge files, forged JSON content | other groups; secrets of others |
| T-MG | Malicious group member / admin | as T-MC plus valid commits: Add/Remove, GCE name changes, ReInit, Update; may try to add foreign leaves, keep a removed device, fork the group | reading epochs after its removal |
| T-OUT | Unauthenticated outsider | any HTTP/WebSocket request: registration without invite, username/token guessing, rate-limit evasion, DoS by size | – |
| T-DEV-U | Thief of an unlocked device | full UI and decrypted state in memory | – (only remote recovery: other device removes it) |
| T-DEV-L | Thief of a locked device / disk image | encrypted IndexedDB, offline passphrase guessing, browser cache, SW cache | passphrase if strong |
| T-DEV-K | Own device compromised: jailbroken/rooted with hostile tweaks, or malware with root/accessibility rights (AE-05 1a; native apps, D-25) | reads app memory and the screen while unlocked, hooks the UI and the Rust core, logs input (passphrase, PIN), can send in the user's name, can fake the jailbreak/root check | secrets never present on the device (other devices' keys); hardware-held keys cannot be exported (Secure Enclave/StrongBox), only used while the device is compromised |
| T-EMP | Recipient with a manipulated device (jailbroken/rooted, patched app, second camera) (AE-05 1b) | gets every message it is meant to read in plaintext; can skip one-time view (AE-04), self-destruct and screenshot protection, keep copies forever, forward them | messages it is not a recipient of; the sender's keys and other chats |
| T-QC | Future quantum computer (harvest now, decrypt later; later live forgery) | breaks X25519/Ed25519/P-256 | ML-KEM-768, ML-DSA-65, SHA-2/AES-256 |
| T-SC | Supply chain | compromised crate/npm package, build tool, CI, GitHub release | – |

## 3. Trust boundaries

1. **Browser ⇄ Cloudflare/server (HTTPS/WSS)** – everything crossing is untrusted in both directions; the server is not trusted for content, identity or code after the first install.
2. **Server responses ⇄ kern (wasm)** – every byte from the server (key packages, credentials, envelopes, MLS messages, blobs, device lists) is parsed by `kern` or `web/src/lib` and must be validated before use.
3. **MLS group ⇄ application layer** – decrypted plaintext from a member is still untrusted input (JSON content, file metadata, group-info extension, sync items).
4. **UI thread ⇄ kern worker** – secrets stay in the worker/wasm memory; the UI gets only what it must display.
5. **Locked ⇄ unlocked device** – the Argon2id key and all decrypted state must exist only while unlocked.
6. **Pinned SW ⇄ server-delivered files** – after TOFU only release-signed manifests with hashes are accepted; `/sw.js` itself remains server-controlled (accepted residual risk, BA-10).
7. **Build ⇄ release ⇄ publication** – lockfiles, toolchain, reproducible build, signing key from the vault, GitHub release hashes.
8. **Server process ⇄ host** – env secrets, SQLite file, blob directory, logs.

## 4. Threats and countermeasures

Severity scale for findings: kritisch (breaks E2E or authenticity without user action), hoch (breaks a stated R-xx guarantee under realistic conditions), mittel (weakens a guarantee or needs unusual conditions), niedrig (hardening).

| ID | Threat | Attacker | Asset | R-xx | Countermeasure (expected) | Reviewer |
|---|---|---|---|---|---|---|
| B-01 | Server substitutes a key package / credential to MITM a new contact | T-OP, T-CF | A1, A4 | R-03, R-04 | credential needs Ed25519 + ML-DSA-65 account co-signature; safety number over both identity keys; QR contacts verified immediately; key change pauses chat | a, c |
| B-02 | Forged or replayed commit, stale epoch, commit fork by the server | T-OP, T-MG | A1, A3 | R-05, R-06 | MLS signatures/confirmation tags; per-group commit ordering + ack; pending commit merges only after ack; Welcome only after ack | a, b |
| B-03 | Foreign leaf / foreign device injected into a 1:1 chat or group | T-MG, T-OP | A1 | R-05, R-06, R-11 | credential checks on Welcome tree, Add, Update, path; receiver accepts only known devices of the contact; group policy (admins, ≤ 50 accounts) | a, c |
| B-04 | Update changes account or device id; ReInit to a weak suite | T-MG | A1, A4 | R-05 | Update may not change identity; ReInit only by admins and only to an allowed suite | a |
| B-05 | Removed member keeps reading (no new epoch, kept device) | T-MG | A1 | R-06 | Remove commit → new epoch; device sync removes gone devices | a |
| B-06 | Harvest-now-decrypt-later of handshakes and envelopes | T-QC, T-OP, T-CF | A1 | R-05, R-10 | X-Wing (ML-KEM-768 + X25519) in MLS and HPKE envelopes; check 0x004E KEM mapping vs draft-ietf-hpke-pq | a |
| B-07 | Quantum forgery of identities | T-QC | A4 | R-04 | ML-DSA-65 co-signature on credentials and release; per-message Ed25519 accepted until a hybrid suite exists (D-19) | a |
| B-08 | Parsing bugs / panics in wire decoding (envelope, frame, credential, MLS) → crash or memory DoS | T-OP, T-MC | A8, A1 | R-10 | `tls_codec` exact parsing, size limits, padding checks; fuzzing (T06) | a |
| B-09 | Malicious content: XSS via message text, file name, group name, username; dangerous MIME/preview; links | T-MC, T-MG | A1, A2 | R-13 | Svelte escaping, no `{@html}`, no link previews, strict CSP, safe download types | c |
| B-10 | Server serves malicious JS/wasm after install | T-OP, T-CF | A6 → all | R-14 | pinned SW, signed manifest, hash check, rollback refusal; residual risk `/sw.js` replacement | c, d |
| B-11 | Malicious first load (TOFU) | T-OP, T-CF | A6 | R-14 | published hashes on GitHub, reproducible build, „Versionen“ view; residual risk | c, d |
| B-12 | Username / device / mailbox enumeration, invite-code or token guessing | T-OUT | A3, A5 | R-01, R-03, R-10 | no search/directory listing, uniform errors, 128-bit+ tokens, token hashes in DB, rate limits | b |
| B-13 | Unauthorised access to another device's inbox, mailbox, blob, push subscription, linking channel | T-OUT, T-MC | A1, A3 | R-07, R-10, R-11 | per-resource tokens/signatures, authz on every route | b |
| B-14 | Resource exhaustion: oversize deposits/blobs, many key packages, WebSocket floods, disk fill | T-OUT, T-MC | A8 | R-07, R-09 | size limits (25 MB files, frame buckets), rate limits, quotas, expiry task | b |
| B-15 | Metadata leakage in DB, logs, push, timing | T-OP, T-CF | A3 | R-10, R-12 | no sender identity on deposit, day-rounded times, empty push, no IPs/tokens in logs, padding buckets | b, c |
| B-16 | SQL injection, path traversal in blob paths or static files | T-OUT | A5, A8 | – | parameterised SQL, refs validated, static files from a fixed root | b |
| B-17 | Data kept past self-destruct / delivery | T-OP (honest-but-curious), T-DEV-L | A9 | R-08, R-09 | immediate delete after delivery, 4-day expiry, client timers, cache cleanup | b, c |
| B-18 | Offline passphrase guessing on a stolen locked device | T-DEV-L | A2 | R-02 | Argon2id (≥ 19 MiB, recommended 64 MiB/t=3), encrypted IndexedDB, no plaintext in SW cache/localStorage | c |
| B-19 | Secrets survive locking (memory, worker, DOM, caches) | T-DEV-U, T-DEV-L | A2, A1 | R-02 | lock terminates/clears the worker, wipes decrypted state, auto-lock | c |
| B-20 | Device linking hijack (QR replay, channel guessing, ticket reuse) | T-OUT, T-OP | A2 | R-11 | ephemeral X-Wing key in QR, one-time ticket, sealed package; server never sees content | a, b, c |
| B-21 | Compromised dependency or build tool | T-SC | A6, all | R-14 | lockfiles, `--locked`, `cargo audit`/`deny`, `npm audit`, reproducible build, pinned toolchain/images | d |
| B-22 | Release key or VAPID key leak | T-OP (host), T-SC | A7 | R-12, R-14 | vault only, never in repo/logs; release key never on the server | d |
| B-23 | Platform layer bypass (native apps later) weakens storage/key protection | T-DEV-L | A2 | R-20 | all storage through `web/src/plattform/`; no direct `indexedDB`/`localStorage` elsewhere | c |
| B-24 | Pre-release crypto library (`openmls 0.10.0-rc.1`) or library bugs (libcrux findings) | T-SC, T-QC | A1, A4 | R-05 | pinned versions, RUSTSEC re-check, D-23 stable switch before BA-11 | a, d |
| B-25 | Over-claiming security in the UI or docs | – (user trust) | – | R-19 | no audit claim; text „KI-gestützte Sicherheitsprüfung, kein professionelles Audit“ (D-08, D-18) | c |
| B-26 | Own device jailbroken/rooted or with malware (AE-05 1a) | T-DEV-K | A1, A2, A3 | R-02, R-20 | **Stays protected:** past messages already deleted by self-destruct; keys in Secure Enclave/StrongBox cannot be copied off the device (use only while compromised); other own devices and contacts can remove the device (remote wipe, BA-21) – afterwards a new epoch locks it out (B-05); attestation (D-27) marks the device „Gerät mit Warnung“ for contacts when the platform reports it. **Not protected:** everything the unlocked app shows or holds (messages, contacts, passphrase as typed), sending in the user's name while compromised; a hidden jailbreak/root (Magisk hide, patched attestation) is not detected. Jailbreak/root check is a warning, not a lock (D-27) | c |
| B-27 | Recipient with a manipulated device bypasses one-time view, self-destruct and screenshot protection (AE-05 1b) | T-EMP | A1, A9 | R-08, R-09 | **Stays protected:** content against everyone who is not a recipient (E2E unchanged); server copies still expire/are deleted (B-17); the sender sees „Gerät mit Warnung“ for the contact when attestation reports a jailbreak/root (D-27). **Not protected:** what a recipient reads they can keep (screenshot, second camera, patched app ignoring deletion); one-time view, self-destruct and screenshot protection are courtesy against honest devices, not a guarantee – UI and docs must say so (B-25) | c |
| B-28 | Store key unwrapped via a weak or stolen unlock factor (AE-03 5) | T-DEV-L, T-DEV-U, account takeover at Apple/Google | A2, A1 | R-02 | Store key (SQLCipher) is wrapped separately per factor: passphrase (12 generated words + number, ≈ 113 bits, Argon2id; never stored, only the wrap), device-bound biometric key (Secure Enclave/StrongBox, not exportable, invalidated on biometric change), optional passkey/security key via WebAuthn PRF (HMAC-secret – symmetric, quantum-resistant; the passkey's ECDSA signature plays no role in encryption). A synced passkey lives in iCloud Keychain / Google Password Manager (E2E by the platform): taking over that account alone is not enough, the wrapped store exists only on the device. No PRF → option not offered. Removing a factor deletes its wrap. **Residual:** the passphrase written on paper is as strong as where it is kept; a device thief who also controls the Apple/Google account and the device PIN can unlock | a, c |
| B-29 | Device type and attestation as metadata (AE-06 4) | T-OP | A3, A5 | R-10 | Server learns at pairing the platform (iOS/Android) and the attestation verdict (App Attest / Play Integrity: ok or warning, D-27) – it must check it to accept the device. Stored: only platform and verdict per device, no attestation blob, hardware ids, model or OS version beyond what the check needs; contacts get the verdict through the device list (signed by the server, so a lying server can mark a device „geprüft“ – attestation protects against modified apps, not against the operator) | c |
| B-30 | Network observer links users via connection metadata; push bypasses Tor (AE-15 5, AE-13) | T-OP, T-CF, T-NET | A3 | R-10, R-12 | Tor (Arti, always on since BA-27/D-34) to the onion service on LXC 114: server and network see no client IP, Cloudflare is not on the path; no switch and no fallback to the normal connection (the core accepts a direct connection only to a loopback test server, `Direkt::lokal`); a stuck bootstrap ends after 90 s in the screen „Verbindungsprobleme“ with retry; rate limits on the Tor path per account/device. BA-20 implementation: onion v3 key derived from vault entry `tor-onion` (never on disk outside LXC 114, owner 10002, mode 400), `tor` container → separate server listener `CHAT_ONION_ADRESSE` that attaches no peer address and ignores `CF-Connecting-IP`; inside Tor plain HTTP/WS to `<onion>:80` (the onion address authenticates the server and encrypts end to end; no DNS, no TLS CA); onion limits per hashed device key/invite/ticket/pairing channel plus one shared onion bucket per purpose (50× the IP limit) and a WebSocket pool of 5 000; the BA-20 `Wahl` transport, its switch, `netz.json` and the rollback flag `CHAT_TOR_STANDARD`/`GET /api/app` are removed (BA-27); relay pings every 30 s, dead after 75 s; Arti dormant in the background. **Residual:** push goes through Apple (APNs) / Google (FCM) outside Tor – they and the server's push call reveal that and when a device gets a message (not from whom or what); timing correlation by a global observer stays possible; the server still sees username, device and mailbox ids per connection; an attacker over Tor can use up the shared onion bucket of the endpoints that name nothing (challenge 6 000/h, registration without invite 500/h, pairing poll) and so delay other Tor users' logins/registrations (they have to wait); bridges (obfs4/Snowflake) are not built yet, so where Tor is blocked the app cannot connect at all (accepted with D-34; the troubleshooting screen says so) | b, c |
| B-31 | Passphrase copied to the clipboard at registration is read by another app or synced to another device (AE-17, D-35) | T-DEV-K, T-DEV-U | A2 | R-22 | iOS: „Kopieren“ puts it on the general pasteboard with `localOnly` (no Universal Clipboard/Handoff) and an expiry of 60 s, the hint „Wird nach 60 Sekunden aus der Zwischenablage gelöscht.“ is shown; text selection on the passphrase is off so the system menu cannot copy it without expiry (BA-27/T04). Android: sensitive clip, cleared after 60 s (BA-24). **Residual (accepted, D-35):** any app in the foreground or a clipboard reader with permission can read it within those 60 s; a password manager or keyboard may store it. | c |

## 5. Accepted residual risks (known before the review)
- `/sw.js` can be replaced by a malicious server (browser limit, BA-10); detection only via the „Versionen“ view.
- First load is trust-on-first-use (B-11).
- Per-message signatures are Ed25519 only until a hybrid MLS suite exists (D-19); a live quantum computer could forge messages from a member but not read them.
- The server sees timing, size buckets and group ids (stable per group); with Tor on it sees no client IP, Cloudflare only on a confirmed fallback (B-30). Push via Apple/Google reveals delivery times outside Tor.
- `openmls =0.10.0-rc.1` pre-release until the stable switch before BA-11 (D-23).
- A compromised own device (B-26) exposes everything the unlocked app can see; protection is detection (attestation warning, best effort), removal by another device and forward secrecy after the next epoch.
- A recipient can always keep what they were allowed to read (B-27); one-time view, self-destruct and screenshot protection only bind honest devices.

## 6. „Was der Server sieht“ (native apps, BA-17)

Source for the app's security screen and the privacy policy; keep in sync with them.

**Sees and stores:** usernames; per account the public identity keys (Ed25519 + ML-DSA-65); per device its credential, MLS key packages, inbox key, platform (iOS/Android) and attestation verdict (B-29), push token (APNs/FCM) if push is on; invite and contact codes only as SHA-256; ciphertext deposits and file blobs (padded size buckets) until fetched or expired; random group/mailbox ids; dates rounded to the day; sealed reports (BA-14).

**Sees while connected, not stored:** which device fetches which mailboxes and when; connection times and sizes; with Tor (default) no IP address, on a confirmed fallback the IP via Cloudflare (used for rate limits, never logged or stored).

**Never sees:** message and file content, file names, previews, contact lists, group names and members' accounts in a group, who sent a deposit, passphrase, passkey/PRF output, biometric data, the device's store key.

**Third parties:** Apple/Google see that and when a device gets a push (not from whom or what); app stores see installs; Cloudflare only on fallback connections.
