# Knowledge

Short findings that save future runs time and tokens. One line per entry.

- 2026-12-04 – Toolchain (BA-02): rustup in ~/.cargo (minimal profile), Rust 1.100.1 pinned in `code/rust-toolchain.toml` with `wasm32-unknown-unknown`, clippy, rustfmt; wasm-pack 0.15.1, wasm-bindgen 0.2.130 (`cargo install --locked`); Node 24.22.3. apt: build-essential, clang 19, lld, protobuf-compiler 3.21 (libsignal's prost-build), cmake, pkg-config. Host has 2 cores/4 GB: first libsignal build ≈ 1 min.
