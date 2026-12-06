# Security review (BA-13) – AI agent team, no professional audit

KI-gestützte Sicherheitsprüfung, kein professionelles Audit (D-08, D-18). Threat model: `docs/bedrohungsmodell.md`; reviewer prompts: `docs/pruefung/auftraege.md`.

## Summary
(filled in T11)

## Findings
Id = `P<area><nr>` (area a protocol, b server, c web client, d supply chain; round 1 unless noted). Severity: kritisch / hoch / mittel / niedrig (definitions in `docs/pruefung/auftraege.md`). Status: offen / behoben (commit, test) / akzeptiert (reason). Locations relative to `code/`.

### Round 1 (2026-12-06, reviewers a–c)

| Id | Severity | Location | Threat | Finding | Status |
|---|---|---|---|---|---|
| PA-01 | hoch | `crates/kern/src/gruppe.rs:436`, `crates/kern/src/gruppeninfo.rs:183`, `web/src/lib/empfangen.ts:217` | B-03 | Username in a credential is self-asserted and not bound to the account; a member can Add an own device named like another member ("alice") and its messages show as "alice" (confirmed by test). Same root cause as PC-01. | offen |
| PA-02 | mittel | `crates/kern/src/gruppe.rs:360`, `web/src/lib/empfangen.ts:150-156` | B-02 | Own pending commit is discarded as soon as any incoming item is a commit, before validation; a replayed/garbage commit leaves the device stuck one epoch behind (confirmed by test). | offen |
| PA-03 | mittel | `web/src/lib/empfangen.ts:156`, `crates/server/src/relais.rs:343` | B-02 | Server's `commit` flag is client-chosen and not checked by receivers; a valid commit deposited as an application item moves clients but not the server mailbox → group stuck. | offen |
| PA-04 | mittel | `web/src/lib/gruppenliste.ts:98-106` | B-03 | Group Welcome auto-accepted if any listed admin is a contact; the admin list is set by the creator, so anyone can create "Bobs Familie" listing Bob as admin and the victim joins automatically. | offen |
| PA-05 | mittel | `crates/kern/src/gruppeninfo.rs:147-166,203` | B-04 | No proposal policy in 1:1 groups (ReInit/GCE/PSK allowed) and no suite allow-list for admin ReInit: a contact can kill the chat via ReInit to 0x0001 (confirmed by test); later a downgrade path. | offen |
| PA-06 | niedrig | `web/src/lib/beziehung.ts:221-228` | B-03 | Key packages of „own“ devices from the server are not checked for the own account identity before Add. | offen |
| PA-07 | niedrig | `crates/kern/src/gruppe.rs:112-127` | B-08 | `beitreten` stores the group before group-info / ≤ 50 checks; a bad Welcome leaves dead groups in state. | offen |
| PA-08 | niedrig | `crates/kern/src/identitaet.rs:101,178`, `anbieter.rs:27,70`, `sitzung.rs:109`, `umschlag.rs:220`, `gruppe.rs:47` | A2 | Temporary secret copies not zeroised; `Debug` on `Ausgang`/`Eintrag` prints tokens/values. | offen |
| PB-01 | hoch | `crates/server/src/ordnung.rs:131-172` | B-02, B-05 | Any token holder can deposit an opaque "commit" with its own `neuer_token`, retiring all other tokens: honest members can no longer commit or remove the attacker (confirmed by test). | offen |
| PB-02 | mittel | `crates/server/src/konto.rs:338,382`, `verzeichnis.rs:125`, `relais.rs:217`, `dateien.rs:227`, `geraete.rs:253`, `kopplung.rs:46` | B-12, B-14 | Per-user rate limits keyed by session; unlimited new sessions multiply limits (username enumeration, key-package draining); sessions table grows (confirmed by test). | offen |
| PB-03 | mittel | `crates/server/src/begrenzung.rs:75-91` | B-12, B-14 | IP limits per full IPv6 address; limiter map unbounded until hourly cleanup. | offen |
| PB-04 | mittel | `crates/server/src/konto.rs:36,76-84` | B-14 | Global challenge store (10 000) can be filled by few IPs → logins/registration/linking fail for everyone. | offen |
| PB-05 | mittel | `crates/server/src/kopplung.rs:26-63` | B-14 | Linking packages in RAM: 1000 × 2 MiB ≈ 2 GiB by one account → OOM; full table blocks linking for all. | offen |
| PB-06 | mittel | `crates/server/src/dateien.rs:195,227-245`, `relais.rs:345-388` | B-14 | No disk quota per account or global; `anfrage`/device-inbox items up to 2 MiB to any target. | offen |
| PB-07 | mittel | `crates/server/src/relais.rs:64-153` | B-14 | Unauthenticated WebSockets without login deadline, idle timeout or connection cap (confirmed by test). | offen |
| PB-08 | mittel | `crates/server/src/relais.rs:203-209`, `ablauf.rs:38-58` | B-14, B-17 | `gruppe_anlegen` unlimited; idle group mailboxes never expire (confirmed by test). | offen |
| PB-09 | mittel | `crates/server/src/db.rs:189,196`, `relais.rs:326`, `konto.rs:289` | B-17 | Account/device ids reused after delete (no AUTOINCREMENT); leftover contact-request items readable by the next account (confirmed by test). | offen |
| PB-10 | niedrig | `crates/server/src/db.rs:351` | B-17 | WAL without `journal_size_limit`/truncating checkpoint; deleted ciphertext may remain in `-wal`. | offen |
| PB-11 | niedrig | `crates/server/src/dateien.rs:224,290,321`, `push.rs:326`, `geraete.rs:386` | B-12 | Plain axum extractors give non-uniform error bodies. | offen |
| PB-12 | niedrig | `crates/server/src/einladungen.rs:108,220` | B-12 | Invite/contact codes have 88 random bits (threat model target 128). | offen |
| PC-01 | hoch | `web/src/ansichten/Chat.svelte:52-55`, `web/src/lib/empfangen.ts:227`, `web/src/lib/inhalt.ts:26` | B-03, B-09 | Group message stores only the sender's username; marker resolved by name → impersonation of a contact in groups (UI side of PA-01). | offen |
| PC-02 | mittel | `web/src/lib/nachrichten.ts:125-143`, `web/src/lib/inhalt.ts:99` | B-09 | File cache key is the sender-chosen message id without group id and no hash check on cached copy → a member can substitute another chat's file. | offen |
| PC-03 | mittel | `web/src/teile/QrScanner.svelte:44-75`, `web/src/lib/beziehung.ts:261,406`, `web/src/ansichten/Sicherheitsnummer.svelte:44-58` | B-01 | Contact QR from a photo sets „verifiziert“; safety-number QR is symmetric, so a screenshot of one's own QR verifies. | offen |
| PC-04 | mittel | `web/src/lib/inhalt.ts:116,141`, `web/src/lib/senden.ts:115` | B-17 | Self-destruct rule last-writer-wins on unbounded sender clock; `zeit = MAX_VALUE` locks the rule forever (confirmed in node). | offen |
| PC-05 | mittel | `web/src/lib/passphrase.ts:21-31` + views | B-18 | Weak passphrases (≥ 12 chars, „Schwach“, dictionary) accepted. | offen |
| PC-06 | mittel | `web/src/sw.ts:51`, `web/src/sw/versionen.ts:172` | B-10, B-11 | Pinning only in `install`; a failed first manifest check leaves the app unpinned until the next release. | offen |
| PC-07 | niedrig | `web/src/sw/versionen.ts:93-103`, `tests/csp.sh:60` | B-10 | SW responses lack Permissions-Policy, COOP, HSTS. | offen |
| PC-08 | niedrig | `web/src/ansichten/Versionen.svelte:42-82` | B-11, B-25 | `versionen.json` link target not validated; absolute wording „nur in der geprüften Version“. | offen |
| PC-09 | niedrig | `web/src` | B-25 | Text „KI-gestützte Sicherheitsprüfung, kein professionelles Audit“ missing (planned T10). | offen |
| PC-10 | niedrig | `web/src/lib/links.ts:6`, `web/src/lib/dateien.ts:175`, `web/src/teile/Anhang.svelte:114` | B-09 | Bidi/invisible characters not stripped from file names or links. | offen |
| PC-11 | niedrig | `web/src/lib/aktualisierung.ts:39,43` | B-23 | `navigator.serviceWorker` used outside `plattform/`. | offen |
| PC-12 | niedrig | `web/src/lib/abgleich.ts:188-192` | B-01 | Synced verification state applied without comparing the identity (unconfirmed). | offen |
| PC-13 | niedrig | `web/src/lib/speicher.ts:115`, `web/src/lib/inhalt.ts:97` | B-15, B-18 | Vault record names (`chat:<group id>`, `datei:<id>`) in plaintext in IndexedDB. | offen |

Checked without finding (round 1, details in the reviewer reports): hybrid credential and leaf-key checks, no merge before validation, key package validation, exporter-derived tokens, envelope/frame parsing (1500-round mutation smoke test, 0 panics), safety number binding, device linking sealing, 0x004E = X-Wing draft-06 consistently in openmls/libcrux/hpke-rs, wasm randomness; server session auth, inbox authz, token windows, commit race, SQL parameterisation, blob/static paths, push SSRF, logs without metadata, expiry, size limits, CF-Connecting-IP trust; CSP and headers, manifest signature/hash/rollback, no `{@html}`, attachment handling, storage encryption, lock wipes worker and keys, key-change pause, empty push.
