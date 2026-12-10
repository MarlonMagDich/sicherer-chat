#!/usr/bin/env bash
# Google Play listing images (BA-25 T08): icon 512×512, feature graphic 1024×500 and phone
# screenshots into android/fastlane/metadata/android/de-DE/images/ (uploaded by the workflow
# with `eintrag: true`). The screenshots are the screen tests in demo mode (CHAT_VORFUEHRUNG=1:
# account „max“, partner „jonas“ with natural texts) against a fresh local test server.
# Usage (from code/): bash build/android_eintragsbilder.sh [port]
set -euo pipefail
cd "$(dirname "$0")/.."
port="${1:-18093}"
ordner="$(mktemp -d "${TMPDIR:-/var/tmp}/eintragsbilder.XXXXXX")"
bash build/testumgebung.sh "$ordner" "$port" >/dev/null
trap '. "$ordner/umgebung"; kill $PIDS 2>/dev/null || true; rm -rf "$ordner"' EXIT
bash build/android.sh --nur-bindungen >/dev/null
cd android
CHAT_UMGEBUNG="$ordner" CHAT_VORFUEHRUNG=1 ./gradlew -q --console=plain :app:testDebugUnitTest \
  --tests '*HauptBildschirme.hauptansicht*' --rerun
CHAT_EINTRAGSBILDER=1 ./gradlew -q --console=plain :app:testDebugUnitTest --tests '*EintragsbilderTest' --rerun
ls fastlane/metadata/android/de-DE/images fastlane/metadata/android/de-DE/images/phoneScreenshots
