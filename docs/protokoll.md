# Protocol v1 – Sicherer Chat

Status: BA-03 (crypto core). Source: `code/crates/kern/src/`. Decisions: D-15, D-19, D-20.
All own structures are TLS-encoded (RFC 8446 presentation language via `tls_codec`; `VLBytes` = QUIC-style variable-length prefix). Own code only composes OpenMLS/libcrux calls; there is no own primitive.

## Version byte
`VERSION = 1` (`anbieter.rs`). It appears in:
- MLS authenticated data of every message we send (`aad = [1]`); any other AAD → `Fehler::Version` / rejected.
- the device credential payload, the inbox-key certificate, the envelope, the safety-number hash input and QR payload, the state exports.
A new version is introduced by a new value, never by reinterpreting v1.

## Wire format v1

| Object | Encoding | Size (measured, wasm) | Where |
|---|---|---|---|
| Account identity `KontoIdentitaet` | `VLBytes ed25519(32) ‖ VLBytes mldsa65(1952)` | 1987 B | `identitaet.rs` |
| Device credential payload `GeraetInhalt` | `u8 version=1 ‖ VLBytes username(≤64, UTF-8) ‖ [16] device id ‖ VLBytes device Ed25519 key ‖ KontoIdentitaet` | – | `identitaet.rs` |
| Device credential `Geraetenachweis` (MLS `BasicCredential.identity`) | `GeraetInhalt ‖ VLBytes Ed25519 sig(64) ‖ VLBytes ML-DSA-65 sig(3309)`; both by the account over `"sicherer-chat/geraet/v1" ‖ tls(GeraetInhalt)` (ML-DSA context string = same label) | ≈ 5.4 KB | `identitaet.rs` |
| Key package | MLS `KeyPackage` (RFC 9420), suite 0x004E, lifetime 30 d (+1 h back-dating), capabilities: only 0x004E, `Basic` credentials, `LastResort` extension | 8059 B | `schluesselpakete.rs` |
| Inbox-key certificate `Postfachausweis` | `u8 version ‖ [16] device id ‖ VLBytes X-Wing public key(1216) ‖ KontoIdentitaet ‖ VLBytes Ed25519 sig ‖ VLBytes ML-DSA-65 sig` over `"sicherer-chat/postfachschluessel/v1" ‖ tls(content)` | 6599 B | `umschlag.rs` |
| Envelope `Umschlag` | `u8 version=1 ‖ VLBytes kem_output ‖ VLBytes ciphertext`; HPKE base mode, suite 0x004E HPKE config (X-Wing, HKDF-SHA384, AES-256-GCM), `info = "sicherer-chat/umschlag/v1"`, `aad = [1]`; plaintext `u8 art (1 Welcome, 2 contact request) ‖ padded frame` | Welcome: 66 680 B (64 KiB bucket) | `umschlag.rs` |
| Application message | MLS `PrivateMessage`; content = padded frame; `aad = [1]` | 1187 B (≤ 1020 B text), 4259 B (≤ 4 KiB) | `nachricht.rs` |
| Contact frame (envelope payload, BA-06) | `u8 version=1 ‖ u8 weg (1 QR, 2 invite code, 3 username, 4 own device) ‖ u8 n ‖ secret[n] ‖ Welcome`; secret = 16-byte one-time QR secret (followed by `0x01` when the QR came from a photo/screenshot → both sides „unverifiziert“, PC-03) or the normalised invite code; QR/code → envelope art 1 to every device inbox (auto-join only if the secret matches one the recipient issued), username → art 2 into the contact-request mailbox, one envelope per device | Welcome + ≤ 258 B | `web/src/lib/beziehung.ts` |
| Contact group setup (BA-06) | initiator: create group, Add all devices of the contact (+ own other devices), merge locally (no mailbox yet), `gruppe_anlegen` with mailbox id + token of that epoch; the server mailbox id stays fixed for the group's lifetime, tokens rotate with commits | – | `web/src/lib/beziehung.ts` |
| Chat content (BA-07) | UTF-8 JSON inside the MLS application message (padded by the kern): `{"v":1,"art":"text","id","zeit","text"}` (id = 16 random bytes base64url for de-duplication, zeit = sender clock ms, text ≤ 4000 chars); deposited with `erwartet` = number of leaves (the sender device reads and acks its own items too); receiver accepts only senders whose leaf is a known device of the contact (same identity and leaf key) or an own device | ≤ 4 KiB bucket for typical text | `web/src/lib/nachrichten.ts` |
| Device linking (BA-09) | QR `Kopplungscode` = `u8 version ‖ [16] channel ‖ VLBytes device Ed25519 ‖ VLBytes X-Wing key` (ephemeral, single use); existing device seals `Kopplungspaket` (account identity incl. secrets, co-signed credential for the shown device key, JSON snapshot `{v, ticket, kontoGruppe, eintraege}`) as envelope art `Kopplung` to that key, relayed on `PUT/GET /api/kopplung/{kanal}`; the new device joins with the one-time ticket (`POST /api/geraete`) | – | `kern/src/kopplung.rs`, `web/src/lib/geraete.ts` |
| Report (BA-14) | JSON `{v:1, melder, gemeldet[{name, identitaet}], chat, grund, kommentar, nachrichten[{von, zeit, text, datei?}], zeit}` (≤ 20 received messages, text ≤ 2000 chars, files by name only) sealed as envelope art `Meldung` (4) to the operator's X-Wing report key (`web/src/meldestelle-schluessel.ts`, secret = access entry `meldestelle`); `POST /api/meldungen {daten}` stores ciphertext + day only (no account link, 90 days, 10/account/day); devices refuse art 4 in their inbox | – | `kern/src/umschlag.rs`, `web/src/lib/melden.ts`, `server/src/meldungen.rs` |
| Own devices in chats (BA-09) | every own device is a leaf of every chat; `geraeteAbgleichen` diffs the server device list with the own leaves per chat: Remove commit for gone devices, Add for missing ones, Welcome in a contact frame with weg 4 and secret = 32-byte chat mailbox id; the receiver joins only chats announced by a sync item (or the Konto-Gruppe from the snapshot), otherwise keeps it up to 4 days | – | `web/src/lib/kontogruppe.ts` |
| „Konto-Gruppe“ sync (BA-09) | MLS group of the own devices only (own mailbox, hidden from the list); content `{"v":1,"art":"abgleich","id","zeit","eintraege":[{s,z,g,w}]}` (≤ 5000 items); keys `kontakt:<gruppe>`, `gruppe:<gruppe>`, `einstellungen`, `geraet:<device id>`; `w = null` deletes; last writer wins by `z` (ms), then device id `g`; local changes are stamped before received items are merged; items from non-own leaves are ignored | – | `web/src/lib/abgleich.ts`, `kontogruppe.ts` |
| Push wake-up (BA-09) | Web Push (RFC 8030) POST with empty body, `TTL: 345600`, `Urgency: high`, `Authorization: vapid t=<ES256 JWT {aud, exp ≤ 12 h, sub}>, k=<P-256 public key>`; subscription `PUT /api/push {art: "webpush", ziel: endpoint}` (only known push service hosts), one per device; service worker shows only „Neue Nachricht“; no content, sender, chat or mailbox id ever | 0 B body | `server/src/push.rs`, `web/src/sw.ts` |
| Group info (BA-08) | private group-context extension `0xF5C1`: `u8 version ‖ VLBytes name ‖ VLBytes admins (concatenated 32-byte account hashes)`; only on real groups (contact groups carry none); policy in every member: Add/Remove/GCE/ReInit by admins (ReInit only to an allowed suite), Remove also by the removed account's own proposal (leave), Update always, ≤ 50 accounts; groups without info (1:1 chats, Konto-Gruppe) allow only Add/Remove/Update in commits and proposals (no ReInit/GCE/PSK, BA-13 PA-05); in every group (1:1 too) all leaves of one account carry the same username (Welcome, Add, Update, update path; BA-13 PA-01) – the UI resolves senders by account identity, never by name | – | `gruppeninfo.rs` |
| Group Welcome (BA-08, BA-13 PA-04) | contact frame weg 5, secret = server mailbox id (fixed at creation, so later joiners cannot re-derive it); auto-joined only for a real group of ≤ 50 accounts whose Welcome sender (GroupInfo signer = committer of the Add, kern `beitretenMitAbsender`) is an admin and a contact by account identity (or this account); otherwise the joined state is deleted at once | – | `web/src/lib/gruppenliste.ts` |
| File message (BA-08) | chat content `{"v":1,"art":"datei","id","zeit","text","datei":{ref,schluessel,hash,name,typ,groesse,vorschau?}}`; blob v1 = frame `u32 BE length ‖ content ‖ 0x00…` padded to a multiple of 256 KiB, chunk i = AES-256-GCM(random 32-byte key, nonce `0^4 ‖ u64 BE i`, aad `"sicherer-chat/datei/v1" ‖ u32 BE i ‖ u8 last`); SHA-256 of the blob checked before decrypting; ≤ 25 MB; thumbnail ≤ 96 px, made by the sender | +16 B per 256 KiB chunk | `web/src/lib/dateien.ts` |
| Blob lifecycle (BA-08) | `POST /api/dateien?erwartet=k` (k = recipient devices), `POST /api/dateien/{ref}/quittung {leser}` after hash + decrypt ok; deleted after k distinct readers or 4 days | – | `server/src/dateien.rs` |
| Padded frame | `u32 BE length ‖ payload ‖ 0x00…`; total = 1, 4, 16, 64 KiB, then multiples of 256 KiB; max payload 16 MiB; non-zero padding or wrong size → rejected | – | `polster.rs` |
| Commit / proposal | MLS `PrivateMessage` (pure-ciphertext wire-format policy), `aad = [1]` | Add (1 device) 16 301 B, Update 9427 B | `gruppe.rs` |
| Welcome | MLS `Welcome` with ratchet-tree extension, only inside an envelope | 16 387 B (2 members) | `gruppe.rs` |
| Mailbox id / delivery token | `MLS-Exporter("sicherer-chat postfach v1" / "sicherer-chat zustellung v1", group id, 32)` per epoch | 32 B each | `postfach.rs` |
| Token hash (server side) | `SHA-256("sicherer-chat/token/v1" ‖ token)` | 32 B | `postfach.rs` |
| Safety number | per account `f = SHA-512` iterated 5200× (`h ← SHA-512(h ‖ tls(identity))`, start `"sicherer-chat/sicherheitsnummer/v1" ‖ 0x01 ‖ tls(identity)`); 6 × 5 digits from `f[0..30]` (`u40 mod 100000`); the two 30-digit halves sorted → 60 digits (12 blocks); QR = `0x01 ‖ min(fa,fb)[0..32] ‖ max(fa,fb)[0..32]` (65 B); QR text `sicherer-chat:sicherheitsnummer:<b64 payload>:<b64 SHA-256(identity)[0..16] of the shower>` – the own QR is refused, only a live camera scan verifies (PC-03) | – | `sicherheitsnummer.rs` |
| State export | provider: `u8 version ‖ u16 storage version ‖ sorted (key, value) list`; session: account, device, inbox key, provider, group ids | ≈ 165 KB (1 group, few key packages) | `anbieter.rs`, `sitzung.rs` |

Test vectors: `crates/kern/tests/sicherheitsnummer.rs` (reproduced independently with Python `hashlib`), Argon2id RFC 9106 §5.3 in `tests/sitzung.rs`.

## MLS parameters

| Parameter | Value |
|---|---|
| Ciphersuite | 0x004E `MLS_128_MLKEM768X25519_AES256GCM_SHA384_Ed25519` (X-Wing KEM; `openmls =0.10.0-rc.1`, `openmls_libcrux_crypto =0.5.0-rc.1`) |
| Leaf signature | Ed25519 device key; PQ authenticity via the ML-DSA-65 account co-signature on the credential (D-19) |
| Group id | 32 random bytes |
| Wire format | pure ciphertext (application, proposals and commits as PrivateMessage) |
| Ratchet tree | carried in the Welcome (extension) |
| Out-of-order tolerance | 128 generations per sender, max. forward jump 2000 |
| Past epochs kept | 5 (`max_past_epochs`) for late application messages |
| Key packages | 100 one-time + 1 last resort per device, 30 days |
| Commit ordering | own commit stays pending until the server's ack (`bestaetigt`); `epoche_veraltet` → `verworfen`, process the winner, retry. A valid foreign commit replaces an own pending commit (cleared by its merge); a forged or replayed one is rejected and leaves it pending. If the own commit shows up in the mailbox while the kern has none pending, the client resyncs (kern already past that epoch → token refresh, else the chat is `gestoert`) instead of failing on every fetch (BA-13 PA-02). The Welcome of a commit is sent only after its ack. The server's `commit` flag of a fetched item is passed into the kern (`empfangen(…, istCommit)`) and must match the MLS content type, else the item is rejected (BA-13 PA-03). A commit item of an epoch the device has not passed yet that the kern rejects (not the own pending commit) marks the chat `gestoert` (persisted): the server already took that commit's `neuer_token`, so nothing is sent in the chat any more and the UI asks for a new group/contact (BA-13 PB-01). |
| Update / delivery (BA-07) | Update commit deposited with `neuer_token` = delivery token of the next epoch, exported from the staged commit (kern `Ausgang.neuerToken`), merged only after the ack; answer lost → commit stays pending, its exact bytes seen in the mailbox = won, else deposited again. Group `abholen` returns `zugestellt_bis` (all items up to it acked by every expected reader, or expired after 4 days) → sender shows „zugestellt“; ack-deletions push `neu`. Per-chat self-destruct rule: content `{"v":1,"art":"regel","id","zeit","regel":{nachAnsehen,ungesehen}\|null}`, last writer wins (zeit, then id) (`web/src/lib/nachrichten.ts`, `epochen.ts`) |
| Credential checks | every credential entering the group (Welcome tree, Add key package, Update proposal, update path) must carry valid Ed25519 + ML-DSA-65 account signatures and match the leaf key; an Update may not change account or device id |
| Update policy | each device sends an Update commit after 7 days or 100 own messages (client scheduler, BA-06+); tested: an Update locks out a copied state (PCS) |
| ReInit | `Gruppe::reinit_vorschlagen(suite)` produces a ReInit proposal (hook for a hybrid-signature suite later), only to a suite of `REINIT_SUITEN` (today only 0x004E; checked on proposing and in every member's commit policy, BA-13 PA-05); 1:1 chats accept no ReInit; commit and successor group follow when needed |
| Argon2id (local store, BA-05) | `argon2id(password, salt ≥ 16 B, m ≥ 19 MiB, t ≥ 2, p = 1)` → 32 B; recommended 64 MiB / t = 3 (≈ 0.4 s in wasm/node) |

## What the server and Cloudflare see

| Observer | Sees | Does not see |
|---|---|---|
| Key directory | username, device ids, device credentials (public keys, account identity), key packages, inbox-key certificates | private keys, contacts, groups |
| Delivery service | group mailbox id (changes each epoch), token hash, deposited PrivateMessages: MLS header (group id, epoch, content type: application/proposal/commit), padded size bucket, time (rounded to the day when stored) | sender (sender data is encrypted, deposits carry no sender identity), plaintext, membership list, who is a member beyond who fetches |
| Envelope inbox | recipient inbox (device), envelope size bucket, time | sender, whether it is a Welcome or contact request, content |
| Push (BA-09, only devices with push on; native: FCM token / APNs token from BA-21) | the device's push endpoint; which mailboxes wake which device (`push_wecker`, from the device's own fetches, dropped after 30 days unused or with the device); when a wake-up was sent | content, sender; the push service (Google/Mozilla/Apple/Microsoft) sees only that and when an empty push reached the device |
| Cloudflare (tunnel, D-11) | client IP, timing, request sizes (the web code it served until BA-17 is gone); with Tor (BA-20, D-26) only confirmed fallback connections pass it | anything inside TLS payloads beyond the above (all of it is ciphertext) |

Note: the MLS group id is visible in PrivateMessage headers; it is random and not linked to accounts, but stable for the group's lifetime (mailbox ids rotate per epoch).

## Web-code integrity (BA-10) – historic
**Historic since BA-17:** the web client is off (D-25); the server serves no `manifest.sig.json`, `versionen.json`, `/sw.js` or assets any more, only `/`, `/impressum`, `/datenschutz`, `/seiten_1.css` and `/api/*`. Native apps rely on store signing, the reproducible Android build (AE-08) and attestation (BA-21). The release key and `kern::release` stay; BA-21 reuses the hybrid signature scheme for device confirmations. Kept below as the record of what was built.

- Release key (access entry `release-signatur`): secret = Ed25519 seed ‖ ML-DSA-65 seed (64 bytes); public = Ed25519 (32) ‖ ML-DSA-65 (1952), compiled into `web/src/release-schluessel.ts`.
- `/manifest.sig.json` = `{"manifest": "<JSON text>", "signatur": "<base64>"}`; signature = Ed25519 (64) ‖ ML-DSA-65 (3309), both over `"sicherer-chat/release/v1" ‖ manifest text` (ML-DSA context = the same label); valid only if both verify.
- Manifest: `{format: 1, app: "sicherer-chat", version, notizen: [..], dateien: {"/path": sha256hex}}` over every dist file except `/manifest.sig.json` and `/versionen.json`. Published hash of a version = SHA-256 of the manifest text (`/versionen.json`, GitHub release `v<version>`).
- Service worker (`web/src/sw/versionen.ts`): first install pins the server's signed version (trust on first use); afterwards pinned files come only from cache `sc-v<version>` (navigations → cached `/index.html`, `/api/` and unlisted files → network). An update is staged only if the signature verifies, the version is higher than the pinned and the staged one, and every file hash matches; it is activated only on the page's `aktivieren` (user confirmed). Cached responses get fixed headers incl. the server's CSP.
- Residual risk (browser limit): `/sw.js` itself is updated by the browser from the server (at most every 24 h, bypassing the worker); a malicious server can replace the worker. The new worker is detected only by comparing published hashes; native apps (store signing) close this gap.

## Native clients: UniFFI boundary and planned wire changes (BA-17 plan, BA-18–BA-21)
**Boundary.** `crates/klient` (BA-18) is the whole client: store, account, contacts, pairing, messaging, sync, self-destruct, one-time view, wipe, network and Tor. Swift (iOS) and Kotlin (Android) call it only through UniFFI (proc-macro exports, generated by `uniffi-bindgen`); the native UIs hold no keys and no protocol logic.
- Crosses the boundary: commands (register, unlock, send, pair, …), view models for display (chat list, messages, contact state, safety number as text/QR payload), events (new message, key change, Tor bootstrap state, lock), German user-facing error texts.
- Never crosses: account/device secrets, MLS state, store key, passphrase after the unlock call (zeroised in Rust), raw server responses.
- Platform callbacks (traits implemented in Swift/Kotlin): biometric key wrap/unwrap (Secure Enclave/StrongBox), passkey PRF, attestation token (App Attest / Play Integrity), push token, secure file paths. Their outputs are opaque byte strings to the core.
- Store: SQLCipher, store key wrapped per factor (passphrase/Argon2id with the parameters above, biometric, PRF); emergency passphrase opens an empty store and wipes (BA-19).

**Port plan BA-18 (split-first, T-18).** `web/src/lib/konto.ts` (605 lines) and `api.ts` (413) do not move 1:1; each Rust module has one job:

| Rust module (`crates/klient/src/`) | Takes over from | Job |
|---|---|---|
| `netz/` (`mod.rs`, `http.rs`, `ws.rs`) | `api.ts` `roh`/`binaer`, `verbindung.ts` | `Transport` trait (HTTP request → status + body; WebSocket open); reqwest + tokio-tungstenite over rustls with the OS trust store; Tor plugs in here (BA-20) |
| `api.rs` | `api.ts` (all endpoint methods, `apifehler.ts` via `fehler.rs`) | Typed endpoints: JSON in/out, base64url, `{"fehler": code}` → `KlientFehler::Server`; one retry after `nicht_angemeldet` |
| `sitzung.rs` | `api.ts` `anmelden`/`geraetSetzen`/`vergessen`, `konto.ts` `geraetAnmelden` | Server session: challenge login signed by `kern::sitzung::Sitzung::anmeldung_signieren`, bearer token, forget on lock |
| `relais.rs` | `verbindung.ts` | Relay WebSocket: `anmelden` first, request ids, replies vs. pushes, reconnect with backoff (1 s doubling to 60 s, ±20 %) |
| `tresor.rs` | `speicher.ts` | SQLCipher store, records by name, crypto state export (`kern`) and account data (`konto`) |
| `entsperren.rs` | `speicher.ts` key wrap, `plattform` `Schluesselablage` | Store key wrapped per factor (passphrase, platform key, passkey PRF) |
| `sperre.rs` | `sperre.ts`, `konto.ts` `sperren` | Auto-lock timer, lock = zeroize + close |
| `konto.rs` | `konto.ts` register/unlock/lock/delete, invites, settings, devices; `schluessel.ts` | Account flows over the modules above; key package top-up (100 + last resort, refill under 20) |
| `passphrase.rs` | `passphrase.ts`, `woerter.ts` | Passphrase generator and rules |
| `kontakte.rs`, `beziehung.rs`, `schluesselwechsel.rs` | same-named `.ts`, `rahmen.ts` | Contacts, relationship setup (QR, name request, code), safety number states, key change pause |
| `kopplung.rs` | `konto.ts` `kopplung*`/`geraetKoppeln`, `geraet.ts`, `geraete.ts` | Device pairing; attestation hook (BA-21); the sync snapshot and joining chats come with messaging (BA-19) |
| `lib.rs` | – | UniFFI object `Klient`: the only exported entry; holds `konto` behind a lock |

Push, reports, files, groups and messaging (`konto.ts` push/melden/nachrichten parts) follow in BA-19/BA-21.

**Port plan BA-19 (split-first, T-18).** The TS class chain `Empfang → Senden → Gruppenverwaltung → Geraeteabgleich → Kontogruppe → Nachrichten` becomes free functions over one `Lauf` (api, relay, unlocked state, changed chats). The `Klient` state mutex replaces the TS `reihe` queue; the TS override points (`teilnahme`, `postfachSetzen`, `nachCommit`, `inhaltAnwenden`, group `abholenJetzt`) become a `Teilnahme` enum (contact / group / Konto-Gruppe) matched in one place. A chat is loaded once per operation and passed as `&mut Chat` through nested fetches, so there is never a second copy. `kontogruppe.ts` (371) and `beziehung.ts` (396) split as follows:

| Rust module (`crates/klient/src/`) | Takes over from | Job |
|---|---|---|
| `nachrichten/inhalt.rs` | `inhalt.ts` | Content format (v1, v2 = one-time flag and „geöffnet“ receipt; unknown newer versions → placeholder), chat/message model, rule last-writer-wins |
| `nachrichten/epochen.rs` | `epochen.ts` | Update policy (7 days / 100 messages), pending commit |
| `nachrichten/teilnahme.rs` | `empfangen.ts` `teilnahme`/`postfachSetzen`, `kontogruppe.ts` overrides | Chat partner of a group id and where its mailbox token lives |
| `nachrichten/empfangen.rs` | `empfangen.ts`, `gruppen.ts` `abholenJetzt` | Fetch → decrypt → sender check → apply → ack; commit ack/merge, Welcome outbox, token self-heal, post-commit refresh, commit of stored leave proposals |
| `nachrichten/senden.rs` | `senden.ts` | Offline queue, deposit with `epoche_veraltet` retry, Update policy, `commit_jetzt` |
| `nachrichten/mod.rs` | `nachrichten.ts` | `Lauf`, chat store, chat list, self-destruct sweep, exported `Klient` methods, background loop (relay pushes, sweep timer) |
| `gruppen/mod.rs`, `gruppen/liste.rs` | `gruppen.ts`, `gruppenliste.ts` | Group create/add/remove/rename/admins/leave; group store, member grouping, group Welcome acceptance (PA-04) |
| `abgleich.rs` | `abgleich.ts` | Sync items (pure): parse, last writer wins, contact value |
| `kontogruppe.rs` | `kontogruppe.ts` (sync part) | Konto-Gruppe creation, stamping local changes, sending items (queue in the `abgleich` record, not in the chat), applying received items, pairing snapshot |
| `eigeneswelcome.rs` | `eigeneswelcome.ts`, `kontogruppe.ts` (Welcome part) | Own-device Welcomes: announced target, signer check, waiting list (4 days), join and record |
| `geraeteabgleich.rs` | `geraeteabgleich.ts` | Own leaves of every chat vs. the server device list (Remove/Add commits) |
| `beziehung.rs` (BA-18) | `beziehung.ts` | Unchanged except envelope routing: frame `eigen` → `eigeneswelcome`, `gruppe` → `gruppen::liste::welcome_annehmen`, art `Loeschbefehl` → `fernloeschen`; BA-18's `wartend` list is migrated once |
| `dateien.rs` | `dateien.ts`, `api.ts` file calls | Blob v1 encryption, upload/download/receipt, file cache in the store |
| `selbstloeschen.rs` | `selbstloeschen.ts` | Rule, expiry, German remaining-time texts |
| `einmal.rs` | – (AE-04) | One-time view: open, close → delete content and cache, receipt, sync item |
| `notfall.rs`, `fehlversuche.rs`, `fernloeschen.rs` | – (AE-09) | Emergency passphrase wipe, failed-attempt counter, remote wipe receiver |

**Wire format** (version byte, MLS, envelopes, padding) stays v1; the native core is byte-compatible with the web client it replaces. Planned server/API changes:

| Section | Change |
|---|---|
| BA-17 (done) | No browser clients: the API sends no CORS headers, the relay WebSocket refuses any `Origin`; operator CLI `server einladung zurueckziehen <code\|id>` |
| BA-18 (done) | Same API (`/api/konto`, challenge login, `/api/einladungen`, `/api/kopplung`, `/api/geraete`); HTTP + WebSocket via reqwest/tokio-tungstenite (rustls) behind a `Transport` trait; attestation hook in pairing left empty |
| BA-19 | Content format gains a one-time-view flag inside the encrypted content (new content version, receivers on the old version show a placeholder); „geöffnet“ synced through the Konto-Gruppe; account-signed wipe command received from the device inbox |
| BA-20 | Onion service on LXC 114 in front of the same server; requests on the onion path are rate-limited per account/device token instead of per IP (no IP exists there) |
| BA-21 | Registration and pairing require an attestation object/token over a server challenge (`herausforderung`); device record gains platform + verdict only; server issues a hybrid-signed device confirmation (Ed25519 + ML-DSA-65, like `kern::release`) bound to the device credential, carried in device lists; `DELETE /api/geraete/{id}` takes an account-signed removal command and queues a wipe; APNs alert „Neue Nachricht“ without content, sender or chat id |

## BA-19 additions (native core, wire v1 unchanged)

- **Content v2 (encrypted, inside the MLS application message).** Same JSON as v1 plus `"einmal": true` on `text` and `datei` (one-time view, AE-04) and the receipt `{"v":2,"art":"geoeffnet","id":<message id>,"zeit":<ms>,"nachricht":<message id>}` sent into the chat when a recipient closes it. A receiver that knows only v1 shows a placeholder for any higher version, so a one-time message never shows as a normal one. Before opening, the list shows neither text nor file details; the sender keeps only the placeholder once the message is out; closing deletes text, file key and cached file. The server sees the same padded sizes, flags and counts as for normal messages (test `einmal::server_sieht_keinen_unterschied`).
- **Sync item `geoeffnet:<chat>:<message id>` → `{zeit}`** in the Konto-Gruppe: the other own devices delete the content too.
- **Control messages v2 (BA-29, AE-20, encrypted, inside the MLS application message).** `{"v":2,"art":"loeschen","id","zeit","nachricht":<message id>}` – the sender deletes its own message for everyone; receivers apply it only if the original sender sent it (own device → own message, contact/member → that member's message, by account identity), and drop message and cached file. `{"v":2,"art":"bildschirmfoto","id","zeit","beschreibung":<≤ 200 chars, no control chars>}` – screenshot notice („Kontaktliste“, „Chatliste“, „Chat mit …“, „Gruppe …“), shown as a system line. `{"v":2,"art":"schutzstatus","id","zeit","bildschirmschutz":<bool>}` – the sending device's screenshot protection; receivers keep a per-device list (chat warning). It is queued on change and, via sync, in every chat that has not seen the current state (new contacts, new groups). Older cores drop unknown `art` values of a known version (no placeholder); the server sees ordinary application messages of the same padding bucket.
- **Remote wipe command** (`kern::loeschbefehl`, envelope art 5 into the target device inbox): `version 1 ‖ device id [16] ‖ time ms u64 BE ‖ Ed25519 sig [64] ‖ ML-DSA-65 sig [3309]`, both signatures by the account keys over `"sicherer-chat/loeschbefehl/v1\0" ‖ version ‖ device id ‖ time`. Accepted only for the receiver's own account and device id; the time is not checked (an offline device must still wipe later), replays are harmless. Klient export `geraet_fernloeschen(geraet)` sends it; the settings UI follows in BA-21.
- **Device wipe** (emergency passphrase, remote wipe, failed-attempt limit): first `huellen.json`, platform key and `fehlversuche.json` are deleted (the store can no longer be opened), then online within 20 s a Remove proposal for the own leaf in every group (another member commits it) and `DELETE /api/geraete/{own id}`, then the SQLCipher files. Own other devices remove the leaf from 1:1 chats and the Konto-Gruppe on their next sync. The failed-attempt limit wipes offline only (no key is available).
- **Server:** `DELETE /api/geraete/{id}` now also accepts the calling device itself (sessions, key packages and inbox go by cascade). The client UI still only offers removing other devices.
- **Emergency passphrase:** a second passphrase wrapper (`art: "notfall"`) of the same store key. With it present both wrappers are always derived on unlock, so the time does not tell them apart. It opens a decoy view: empty lists, every other call fails like offline.
- **Failed attempts:** `fehlversuche.json` next to the store `{anzahl, bis, loeschenNach}` (readable while locked, not secret): from the 5th wrong passphrase 30 s wait, doubling up to 1 h; optional wipe after 5/10/20 (default off).

## BA-21 additions (attestation, device confirmation, remote removal, APNs)
- **Attestation** (D-27): `POST /api/konto` and `POST /api/geraete` take `attestierung: {art, daten, warnung}`. Client data = the signed registration/pairing message (contains the server challenge, inbox, SHA-256(credential), name/ticket); `art` „apple“: `daten` = base64 App Attest object with `clientDataHash` = SHA-256(message), checked against the pinned Apple App Attestation Root CA, app ids `CHAT_APPLE_APPS`, counter 0, key id = SHA-256(leaf key); development AAGUID only with `CHAT_APPLE_ENTWICKLUNG=an` (level warnung). `art` „google“: Play Integrity token, `requestHash` = base64url(no pad) of SHA-256(message), decoded via Google (`CHAT_PLAY_INTEGRITY_DIENSTKONTO` or the FCM account, `CHAT_ANDROID_PAKET`, optional `CHAT_ANDROID_ZERTIFIKATE`), `PLAY_RECOGNIZED` required, ≤ 10 min old; device integrity → `app`, else `warnung`. `warnung: true` (app's own root/jailbreak checks) can only lower the level. Errors `403 attestierung_fehlt` / `attestierung_ungueltig` (before the invite is consumed). Switch `CHAT_ATTESTIERUNG=pflicht|aus` (binary default `pflicht`; `aus` = rollback, then a valid attestation still gives a level). Stored: only `geraete.stufe` and the confirmation.
- **Device confirmation**: `version 1 ‖ stufe (1 app, 2 warnung) ‖ Ed25519 sig [64] ‖ ML-DSA-65 sig [3309]` over `"sicherer-chat/geraetebestaetigung/v1" ‖ version ‖ stufe ‖ SHA-256(credential)` (ML-DSA context the same string; key format of `kern::release`, server key `geraete-signatur` via `CHAT_GERAETE_SCHLUESSEL`, public key pinned in `klient/src/geraeteschluessel.bin`, SHA-256 `0603e9f8…3935353a`, printed by `server geraeteschluessel`). Carried as `bestaetigungen` (parallel to `ausweise`) in `GET /api/verzeichnis/{name}`, `bestaetigung` per device in `GET /api/schluesselpakete/{name}`, `stufe`/`bestaetigung` in `GET /api/geraete`. Klient `kontakt_geraetestufe(name)`: „App (geprüft)“ only if every device co-signed by the contact's identity has a valid app confirmation, else „Gerät mit Warnung“.
- **New device notice**: a further device of a known contact identity sets `KontaktAnsicht.neues_geraet` (not a key change, no pause) until `neues_geraet_gesehen(gruppe)`.
- **Remote removal**: removing *another* own device needs body `{herausforderung, signatur_ed25519, signatur_mldsa, loeschbefehl?}`, hybrid signature of the calling device over `"sicherer-chat/geraet-entfernen/v1\0" ‖ challenge ‖ id (i64 BE)`; foreign ids `404`. `loeschbefehl` (the `kern::loeschbefehl` for the target) is kept 365 days under the target's device key; its next login with valid signatures gets `410 {fehler: geraet_entfernt, loeschbefehl}` and the device wipes after verifying it with its account keys. Self-removal needs no body. The issuing device commits Remove in every chat (`geraeteabgleich`).
- **APNs** (`art` „apns“, `ziel` = hex device token): `POST /3/device/{token}` over HTTP/2, `apns-push-type: alert`, `apns-topic` = `CHAT_APNS_THEMA`, priority 10, expiration +4 days, collapse id `neu`, ES256 provider token (`.p8` from `apns-schluessel` via `CHAT_APNS_SCHLUESSEL`, `CHAT_APNS_SCHLUESSEL_ID`, `CHAT_APNS_TEAM`, renewed every 40 min). Body exactly `{"aps":{"alert":"Neue Nachricht","sound":"default"}}`; 410/BadDeviceToken drop the subscription.

## Server limits clients must respect (BA-13 T08)
- WebSocket `/api/ws`: send `anmelden` within 10 s, frames before it ≤ 4 KiB (else the socket closes); the server pings every 30 s and closes a socket silent for 75 s (clients must answer pings); ≤ 64 sockets per IPv4 address / IPv6 /64 (HTTP 429 before the upgrade), ≤ 16 logged-in sockets per device (`anmelden` → `zu_viele_anfragen`). Clients reconnect and log in again.
- Sessions: ≤ 5 per device; a new login ends the oldest one (`nicht_angemeldet` on it → log in again).
- Deposits: `anfrage` items ≤ 516 KiB (contact-request envelope, 256 KiB bucket + headroom), group application items ≤ 260 KiB, other items ≤ 2 MiB; per account and UTC day ≤ 256 MiB of deposits and ≤ 1 GiB of blobs (`zu_viele_anfragen`); while the server's disk is low, deposits and uploads fail with `speicher_voll` (409).
- Rate limits are per device or account, never per session: key-package lookups 60/h per account and 30/h per account and looked-up name; directory lookups `GET /api/verzeichnis/{name}` (inbox certificates of the name's devices; clients check an incoming contact's name against it, PA2-02) 120/h per account; contact requests 100/h per sender account and 10/h per sender and target account; 600 deposits/h per sender account and device inbox (per-target limits are never shared by all callers, PB2-02); `gruppe_anlegen` 100/h per account; ≤ 2 open linking channels per account.
- Group mailboxes without items and without any deposit or fetch for 60 days are deleted (`nicht_gefunden` afterwards).
- Invites: ≤ `einladungen_pro_konto` open per account and ≤ twice that created per account in 30 days, consumed ones included (`einladungen_monat`, 409; PB2-03).
- Full in-memory tables (rate-limit counters, challenge replay cache) drop entries instead of refusing everyone (PB2-01).
- Invite and contact codes: 32 Crockford characters (8 groups of four, 128 random bits); 24-character codes issued before stay valid until expiry. Clients treat codes as opaque text.

## Open for later sections
- Switch to stable OpenMLS 0.10.x before BA-13 (D-20); check 0x004E = `XWingKemDraft6` against draft-ietf-hpke-pq.
- Chunking of attachments above 64 KiB (frames are padded to 256 KiB multiples today, sent as one message).
- Hybrid signature suite via ReInit once OpenMLS offers one (D-19).
