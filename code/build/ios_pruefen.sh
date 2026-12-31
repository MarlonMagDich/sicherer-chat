#!/usr/bin/env bash
# Linux check of the iOS app (BA-22; the real build and the UI tests run on the macOS runner,
# .github/workflows/ios-tests.yml): bindings into ios/Pakete/ChatKern, `swift test` of the
# package against the host libklient, syntax check of the SwiftUI/UIKit sources (no type check
# without the iOS SDK) and that SichererChat.xcodeproj matches project.yml (if xcodegen exists).
set -euo pipefail
cd "$(dirname "$0")/.."
bash build/ios.sh --nur-bindungen >/dev/null
# End-to-end test of the models against a local server + gegenstelle (EndeZuEndeTests).
umg="$(mktemp -d)"
port=$((20000 + RANDOM % 20000))
bash build/testumgebung.sh "$umg" "$port" >/dev/null
# shellcheck disable=SC1091
. "$umg/umgebung"
trap 'kill $PIDS 2>/dev/null || true; rm -rf "$umg"' EXIT
(cd ios/Pakete/ChatKern && CHAT_SERVER="$CHAT_SERVER" CHAT_EINLADUNG="$CHAT_EINLADUNG" \
  CHAT_KONTAKTCODE="$CHAT_KONTAKTCODE" swift test -q 2>&1 | tail -n 40) >"$umg/test.log" ||
  { cat "$umg/test.log"; exit 1; }
cat "$umg/test.log"
grep -q "with 0 failures" "$umg/test.log"
if grep -q "skipped" "$umg/test.log"; then echo "Ende-zu-Ende-Test übersprungen"; exit 1; fi
find ios/App ios/UITests -name '*.swift' -print0 | xargs -0 swiftc -parse
xg="$(command -v xcodegen || echo "$HOME/.local/bin/xcodegen")"
if [ -x "$xg" ]; then
  kopie="$(mktemp -d)"
  rsync -a --exclude .build --exclude SichererChat.xcodeproj ios/ "$kopie/"
  (cd "$kopie" && "$xg" --quiet >/dev/null)
  diff -r "$kopie/SichererChat.xcodeproj" ios/SichererChat.xcodeproj
  rm -rf "$kopie"
fi
echo "iOS (Linux): ok"
