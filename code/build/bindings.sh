#!/usr/bin/env bash
# Generates the UniFFI bindings of crates/klient for Swift (iOS) and Kotlin (Android).
# Usage (from code/): bash build/bindings.sh [ziel-verzeichnis]   (default build/bindungen)
# Library mode: the bindings are read from the compiled library's metadata, so they always
# match the exported Rust API. Platform builds (xcframework, Android .so) come in BA-22/BA-24.
set -euo pipefail
cd "$(dirname "$0")/.."
[ -f "$HOME/.cargo/env" ] && . "$HOME/.cargo/env"
ziel="${1:-build/bindungen}"

cargo build -p klient --release --locked -q
case "$(uname -s)" in
  Darwin) bibliothek="${CARGO_TARGET_DIR:-target}/release/libklient.dylib" ;;
  *) bibliothek="${CARGO_TARGET_DIR:-target}/release/libklient.so" ;;
esac

for sprache in swift kotlin; do
  rm -rf "${ziel:?}/$sprache"
  cargo run -p klient --features bindgen --bin uniffi-bindgen --release --locked -q -- \
    generate --library "$bibliothek" --language "$sprache" --out-dir "$ziel/$sprache" --no-format
done
ls "$ziel"/swift/klient.swift "$ziel"/swift/klientFFI.h "$ziel"/kotlin/uniffi/klient/klient.kt >/dev/null
echo "Bindungen: $ziel/swift, $ziel/kotlin"
