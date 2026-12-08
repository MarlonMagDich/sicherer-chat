#!/usr/bin/env bash
# Builds the Rust core for iOS and fills the Swift package ios/Pakete/ChatKern (BA-22):
#   Sources/Klient/klient.swift          UniFFI bindings (generated, not committed)
#   Sources/klientFFI/                   C header + module map (generated, not committed)
#   klientFFI.xcframework                static libklient for device + simulator (macOS only)
# Usage (from code/):
#   bash build/ios.sh                    macOS with Xcode: bindings + XCFramework (release)
#   bash build/ios.sh --nur-bindungen    any host: bindings + host libklient (Linux tests)
# Afterwards on macOS: `cd ios && xcodegen` (if project.yml changed) and open SichererChat.xcodeproj.
set -euo pipefail
cd "$(dirname "$0")/.."
[ -f "$HOME/.cargo/env" ] && . "$HOME/.cargo/env"
paket=ios/Pakete/ChatKern
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

bash build/bindings.sh "$tmp" >/dev/null
mkdir -p "$paket/Sources/Klient" "$paket/Sources/klientFFI/include"
cp "$tmp/swift/klient.swift" "$paket/Sources/Klient/klient.swift"
cp "$tmp/swift/klientFFI.h" "$paket/Sources/klientFFI/include/klientFFI.h"
# System-library module for non-Apple hosts (links the host libklient from target/release).
cat >"$paket/Sources/klientFFI/module.modulemap" <<'EOF'
module klientFFI [system] {
    header "include/klientFFI.h"
    link "klient"
    export *
}
EOF

if [ "${1:-}" = "--nur-bindungen" ]; then
  echo "Bindungen: $paket/Sources (Host-Bibliothek: target/release)"
  exit 0
fi

[ "$(uname -s)" = Darwin ] || { echo "Das XCFramework lässt sich nur auf macOS mit Xcode bauen." >&2; exit 1; }
export IPHONEOS_DEPLOYMENT_TARGET=17.0
ziele=(aarch64-apple-ios aarch64-apple-ios-sim x86_64-apple-ios)
rustup target add "${ziele[@]}" >/dev/null
for z in "${ziele[@]}"; do
  cargo build -p klient --release --locked --target "$z" -q
done

mkdir -p "$tmp/kopf" "$tmp/sim"
cp "$tmp/swift/klientFFI.h" "$tmp/kopf/klientFFI.h"
printf 'module klientFFI {\n    header "klientFFI.h"\n    export *\n}\n' >"$tmp/kopf/module.modulemap"
lipo -create target/aarch64-apple-ios-sim/release/libklient.a target/x86_64-apple-ios/release/libklient.a \
  -output "$tmp/sim/libklient.a"
rm -rf "$paket/klientFFI.xcframework"
xcodebuild -create-xcframework \
  -library target/aarch64-apple-ios/release/libklient.a -headers "$tmp/kopf" \
  -library "$tmp/sim/libklient.a" -headers "$tmp/kopf" \
  -output "$paket/klientFFI.xcframework" >/dev/null
echo "XCFramework: $paket/klientFFI.xcframework"
