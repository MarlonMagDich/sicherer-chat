#!/usr/bin/env bash
# Linux check of the iOS app (BA-22; the real build and the UI tests run on the macOS runner,
# .github/workflows/ios-tests.yml): bindings into ios/Pakete/ChatKern, `swift test` of the
# package against the host libklient, syntax check of the SwiftUI/UIKit sources (no type check
# without the iOS SDK) and that SichererChat.xcodeproj matches project.yml (if xcodegen exists).
set -euo pipefail
cd "$(dirname "$0")/.."
bash build/ios.sh --nur-bindungen >/dev/null
(cd ios/Pakete/ChatKern && swift test -q 2>&1 | tail -n 40)
find ios/App ios/UITests -name '*.swift' -print0 | xargs -0 swiftc -parse
xg="$(command -v xcodegen || echo "$HOME/.local/bin/xcodegen")"
if [ -x "$xg" ]; then
  kopie="$(mktemp -d)"
  trap 'rm -rf "$kopie"' EXIT
  rsync -a --exclude .build --exclude SichererChat.xcodeproj ios/ "$kopie/"
  (cd "$kopie" && "$xg" --quiet >/dev/null)
  diff -r "$kopie/SichererChat.xcodeproj" ios/SichererChat.xcodeproj
fi
echo "iOS (Linux): ok"
