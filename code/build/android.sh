#!/usr/bin/env bash
# Builds the Rust core for Android and fills the app module android/app (BA-24):
#   src/main/java/uniffi/klient/klient.kt   UniFFI Kotlin bindings (generated, not committed)
#   src/main/jniLibs/<abi>/libklient.so     core library per ABI (generated, not committed)
# Usage (from code/):
#   bash build/android.sh                   arm64-v8a + x86_64 (device + emulator), release
#   bash build/android.sh --nur-bindungen   bindings only (host build)
#   ANDROID_ABIS="arm64-v8a" bash build/android.sh   restrict the ABIs
# Needs: rustup targets aarch64-linux-android / x86_64-linux-android, cargo-ndk,
# ANDROID_NDK_HOME (or ANDROID_HOME with ndk/<version>).
set -euo pipefail
cd "$(dirname "$0")/.."
[ -f "$HOME/.cargo/env" ] && . "$HOME/.cargo/env"
app=android/app/src/main
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

bash build/bindings.sh "$tmp" >/dev/null
mkdir -p "$app/java/uniffi/klient"
# JNA detaches a native thread after every callback. On Android that aborts the process when a
# tokio thread re-enters Kotlin while a callback is still on its stack ("attempting to detach
# while still running code", e.g. async continuation → nameFrei). Keep callback threads attached
# (`Native.detach(false)` inside each callback; the tokio threads are long-lived).
sed -E 's/^( *override fun callback\(.*\)(: [A-Za-z]+)? \{)$/\1 com.sun.jna.Native.detach(false);/' \
  "$tmp/kotlin/uniffi/klient/klient.kt" >"$app/java/uniffi/klient/klient.kt"
n="$(grep -c 'override fun callback(.*com.sun.jna.Native.detach(false);' "$app/java/uniffi/klient/klient.kt")"
[ "$n" = "$(grep -c 'override fun callback(' "$app/java/uniffi/klient/klient.kt")" ] && [ "$n" -gt 0 ] ||
  { echo "JNA-Anpassung der Bindungen fehlgeschlagen ($n)" >&2; exit 1; }

if [ "${1:-}" = "--nur-bindungen" ]; then
  echo "Bindungen: $app/java/uniffi/klient/klient.kt"
  exit 0
fi

if [ -z "${ANDROID_NDK_HOME:-}" ]; then
  sdk="${ANDROID_HOME:-${ANDROID_SDK_ROOT:-$HOME/android-sdk}}"
  ANDROID_NDK_HOME="$(ls -d "$sdk"/ndk/* 2>/dev/null | sort -V | tail -1)"
  export ANDROID_NDK_HOME
fi
[ -d "${ANDROID_NDK_HOME:-}" ] || { echo "Android-NDK nicht gefunden (ANDROID_NDK_HOME setzen)." >&2; exit 1; }

read -r -a abis <<<"${ANDROID_ABIS:-arm64-v8a x86_64}"
for abi in "${abis[@]}"; do
  case "$abi" in
    arm64-v8a) rustup target add aarch64-linux-android >/dev/null ;;
    x86_64) rustup target add x86_64-linux-android >/dev/null ;;
    *) echo "Unbekannte ABI: $abi" >&2; exit 1 ;;
  esac
done
args=()
for abi in "${abis[@]}"; do args+=(-t "$abi"); done
rm -rf "$app/jniLibs"
# API 28 = minSdk of the app; 16 KB page alignment is required by Google Play for API 35+.
RUSTFLAGS="${RUSTFLAGS:-} -C link-arg=-Wl,-z,max-page-size=16384" \
  cargo ndk "${args[@]}" -P 28 -o "$app/jniLibs" build -p klient --release --locked -q
# cargo-ndk copies every cdylib of the graph; the app needs only libklient.
rm -f "$app"/jniLibs/*/libkern.so
ls "$app"/jniLibs/*/libklient.so
