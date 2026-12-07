# Sicherer Chat

Ende-zu-Ende- und quantensicher verschlüsselter Chat mit deinen Kontakten – unter
[chat.marlonmagdich.de](https://chat.marlonmagdich.de).

> Im Aufbau, noch nicht nutzbar.

## Sicherheit

**KI-gestützte Sicherheitsprüfung, kein professionelles Audit.** Vor dem Start hat ein Team
aus KI-Agenten das System anhand eines schriftlichen Bedrohungsmodells geprüft
(`docs/bedrohungsmodell.md`). Gefundene Schwachstellen wurden behoben oder mit Begründung
als Restrisiko festgehalten (`docs/sicherheitspruefung.md`). Ein unabhängiges, professionelles
Audit hat nicht stattgefunden.

## Development notes

- **Protocol:** [OpenMLS](https://github.com/openmls/openmls) with ciphersuite 0x004E
  (X-Wing = X25519 + ML-KEM-768, AES-256-GCM, SHA-384, Ed25519) plus an ML-DSA-65
  co-signature from libcrux; compiled to WebAssembly for the browser.
- **Layout:** `code/crates/kern` (Rust protocol core → wasm), `code/crates/server`
  (axum relay and key directory, stores only ciphertext), `code/web` (Vite + TypeScript +
  Svelte 5 PWA). Decisions in `docs/entscheidungen.md`, concept in `docs/konzept.md`.
- **Toolchain:** Rust via rustup (version pinned in `code/rust-toolchain.toml`, target
  `wasm32-unknown-unknown`), wasm-pack, Node 24.
- **Checks:** `cd code && bash tests/pruefen.sh` (fmt, clippy, tests, wasm build and the
  OpenMLS gate in node, web tests, type check, build).
- **Run locally:** `cd code && bash tests/pruefen.sh && CHAT_WEB=web/dist cargo run -p server`
  → http://127.0.0.1:8080 (`CHAT_ADRESSE`, `CHAT_DATEN`, `CHAT_WEB`).

## License

Apache-2.0, see [LICENSE](LICENSE).
