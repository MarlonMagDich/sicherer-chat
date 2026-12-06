# Decisions

| ID | Decision | Date |
|---|---|---|
| D-01 | Access: registration by invite only; keep a switch to open it to everyone later (admin: „Nur mit Einladung, aber offen halten für Offen für alle im späteren Verlauf“) | 2026-12-04 |
| D-02 | Self-destruct default: 1 day after viewing, 4 days if not viewed; default and per-chat value changeable (admin: „1 Tag, nachdem man sie angesehen hat. 4 Tage, wenn man sie nicht ansieht. Bei beidem lässt sich der Standard sowie pro Chat die Zahl ändern.“) | 2026-12-04 |
| D-03 | Groups in v1 as pairwise sessions (own solution, fully PQ), max 50 members (→ superseded by D-15: native MLS groups) | 2026-12-04 |
| D-04 | Images and files in v1, max 25 MB per file | 2026-12-04 |
| D-05 | Web app (PWA) first; native apps later (→ amended by D-16: apps right after go-live) | 2026-12-04 |
| D-06 | Undelivered items stay on the server at most 4 days | 2026-12-04 |
| D-07 | Hosting: own container in the Werkstatt behind the reverse proxy, domain chat.marlonmagdich.de | 2026-12-04 |
| D-08 | No external audit for now; do not market as audited/„100 % sicher“ (→ amended by D-18) | 2026-12-04 |
| D-09 | Crypto: hybrid X25519 + ML-KEM-768 (KEM), Ed25519 + ML-DSA (signatures), versioned protocol for crypto agility; no RSA (→ signatures amended by D-19) | 2026-12-04 |
| D-10 | Protocol core libsignal (AGPL-3.0, PQXDH + Triple Ratchet/SPQR) compiled to wasm; whole code public on GitHub under AGPL-3.0; own hybrid layer (ML-DSA co-signature, X-Wing outer envelope) from libcrux. Fallback to own composition only if the BA-02 wasm spike fails (admin: „libsignal + public repo (Recommended)“) (→ superseded by D-15 and D-17) | 2026-12-04 |
| D-11 | chat.marlonmagdich.de via Cloudflare tunnel from an own LXC; Cloudflare accepted as metadata observer (admin: „Cloudflare tunnel (Recommended)“) | 2026-12-04 |
| D-12 | Go-live only when complete: development and acceptance locally, deploy section last (BA-11) (admin: „Only when complete“) | 2026-12-04 |
| D-13 | Old Secure Chat (marlonmagdich.de/secure-chat, mmd-studio) is replaced later; independent, no migration of data or code (admin: „Replace it later“) | 2026-12-04 |
| D-14 | Stack: Rust server (axum, SQLite) and Rust/wasm crypto core in one Cargo workspace; client Vite + TypeScript + Svelte 5; Rust via rustup on the Werkstatt host | 2026-12-04 |
| D-15 | Protocol core OpenMLS (MIT) with the X-Wing ciphersuite (X25519 + ML-KEM-768) instead of libsignal; supersedes D-10. 1:1 chats are 2-member MLS groups, groups native MLS (replaces the pairwise approach of D-03; max 50 members stays). PQ signatures (ML-DSA) checked in planning: OpenMLS suite if available, else co-signature layer from libcrux. Reason: App Store compatibility without own protocol (admin: „Audit kann ich ja per KI Agentteam machen, das reicht mir wenn wir es nicht selber bauen sondern irgendiwe OpenMLS nutzen. Dann würds doch sinn machen das von anfang an zu machen damit wir das ganze nicht doppelt machen oder“) | 2026-12-04 |
| D-16 | Native apps iOS + Android (Capacitor) directly after the web go-live, as own sections; web code built app-ready from the start (abstractions for storage, key storage, push); admin has existing store developer accounts (admin: „Web zuerst, Apps direkt danach“) | 2026-12-04 |
| D-17 | License Apache-2.0, public repo (replaces the AGPL part of D-10) (admin: „Öffentlich, Apache-2.0 (Empfohlen)“) | 2026-12-04 |
| D-18 | Security review by an AI agent team before go-live (amends D-08); still no claim of a professional audit | 2026-12-04 |
| D-19 | PQ signatures: MLS ciphersuite 0x004E `MLS_128_MLKEM768X25519_AES256GCM_SHA384_Ed25519` (X-Wing KEM, Ed25519 per message); own ML-DSA-65 co-signature (libcrux-ml-dsa) over account identity and device credentials, part of the safety number; groups move to a hybrid-signature suite via MLS ReInit once OpenMLS offers one. Confidentiality hybrid-PQ now; per-message forgery would need a live quantum computer. Amends D-09; supersedes 0x004D named in D-15 (expired draft) (admin: „X-Wing+Ed25519 + co-sig (Recommended)“) | 2026-12-04 |
| D-20 | `openmls` pinned `=0.10.0-rc.1` (with `openmls_libcrux_crypto` of the same release); switch to a stable 0.10.x is mandatory before the AI security review (BA-13) (admin: „0.10 rc, stable before review (Recommended)“); amended by D-23 | 2026-12-04 |
| D-21 | App builds and store uploads on GitHub Actions (macOS runner for iOS, Linux for Android, fastlane); store credentials live in the vault and are copied into GitHub encrypted secrets by script, never shown (admin: „GitHub Actions (Recommended)“) | 2026-12-04 |
| D-22 | Native push: Android via FCM data message without content, iOS via APNs with the generic text „Neue Nachricht“; no sender, chat or content in any push (admin: „FCM, empty payload (Recommended)“) | 2026-12-04 |
| D-23 | Amends D-20: no stable `openmls` 0.10.x exists on crates.io or GitHub (2026-12-06; newest stable 0.9.2 uses the legacy PQ key derivation), so BA-13 reviews `=0.10.0-rc.1` / `openmls_libcrux_crypto =0.5.0-rc.1`; the switch to a stable 0.10.x is mandatory before go-live (BA-11) in its own section with a full re-test; until then the pre-release pin is an accepted risk. D-20 closed (admin: „Keep rc, amend D-20 (Recommended)“) | 2026-12-06 |
