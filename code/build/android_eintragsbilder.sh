#!/usr/bin/env bash
# Google Play listing images (BA-25 T08): icon 512×512, feature graphic 1024×500 and phone
# screenshots into android/fastlane/metadata/android/de-DE/images/ (uploaded by the workflow
# with `eintrag: true`). The screenshots come from the screen tests (android/app/build/bildschirme),
# so run build/android_pruefen.sh with CHAT_UMGEBUNG (build/testumgebung.sh) first.
set -euo pipefail
cd "$(dirname "$0")/../android"
CHAT_EINTRAGSBILDER=1 ./gradlew -q --console=plain :app:testDebugUnitTest --tests '*EintragsbilderTest' --rerun
ls fastlane/metadata/android/de-DE/images fastlane/metadata/android/de-DE/images/phoneScreenshots
