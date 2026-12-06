#!/usr/bin/env bash
# Canonical, reproducible web build (BA-10 T05): kern wasm + web dist, run from anywhere.
# Same inputs (commit, toolchain from rust-toolchain.toml, lockfiles, Dockerfile.build
# versions) give byte-identical web/dist. Paths are remapped so the checkout location and the
# cargo home do not end up in the wasm; timestamps come from SOURCE_DATE_EPOCH.
set -euo pipefail
cd "$(dirname "$0")/.."
[ -f "$HOME/.cargo/env" ] && . "$HOME/.cargo/env"

export SOURCE_DATE_EPOCH="${SOURCE_DATE_EPOCH:-$(git log -1 --format=%ct)}"
export CARGO_INCREMENTAL=0
export RUSTFLAGS="--remap-path-prefix=$PWD=/quelle --remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=/cargo"
export TZ=UTC LC_ALL=C.UTF-8

wasm-pack build crates/kern --release --target web --out-dir ../../web/src/kern/pkg --no-pack
npm --prefix web ci --no-audit --no-fund
npm --prefix web run build
