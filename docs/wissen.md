# Knowledge

Short findings that save future runs time and tokens. One line per entry.

- 2026-12-04 – Toolchain (BA-02): rustup in ~/.cargo (minimal profile), Rust 1.100.1 pinned in `code/rust-toolchain.toml` with `wasm32-unknown-unknown`, clippy, rustfmt; wasm-pack 0.15.1, wasm-bindgen 0.2.130 (`cargo install --locked`); Node 24.22.3. apt: build-essential, clang 19, lld, protobuf-compiler 3.21 (libsignal's prost-build), cmake, pkg-config. Host has 2 cores/4 GB: first libsignal build ≈ 1 min.
- 2026-12-04 – libsignal wasm gate (BA-02 T02) **passed**: libsignal-protocol tag v0.109.0 builds for wasm32-unknown-unknown; `crates/kern/tests/spike.rs` (native) and `tests/spike_node.mjs` (wasm-pack nodejs, .wasm 583 KB release) both run PQXDH (Kyber1024) + 4 alternating messages with non-empty SPQR payload (37/4 bytes), session version ≥ 4.
- libsignal on wasm32: needs `getrandom` 0.3 **and** 0.4 with feature `wasm_js` as direct target deps (crypto-common pulls 0.4); `SystemTime::now()` panics on wasm → always pass time in from JS (`message_encrypt(now)`, records via `::new(…, Timestamp)`, never `KyberPreKeyRecord::generate`); libsignal's multi-recipient sealed sender uses `rayon::scope` – avoid on wasm (we use our own X-Wing envelope, D-14).
