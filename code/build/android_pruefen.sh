#!/usr/bin/env bash
# Android checks on the Werkstatt host (BA-24, in tests/pruefen.sh): Kotlin bindings from the
# host libklient, Kotlin compile of app and instrumented tests, JVM unit tests and Robolectric
# screen tests (BildschirmTest; tests that need a test server run when CHAT_UMGEBUNG points at
# a `build/testumgebung.sh` folder, otherwise they are skipped). Emulator UI tests run in CI
# (.github/workflows/android-tests.yml): this host has no KVM.
# Needs the Android SDK (ANDROID_HOME or ~/android-sdk) and JDK 17+.
set -euo pipefail
cd "$(dirname "$0")/.."
sdk="${ANDROID_HOME:-$HOME/android-sdk}"
[ -d "$sdk" ] || { echo "Android-SDK fehlt ($sdk)" >&2; exit 1; }
[ -f android/local.properties ] || echo "sdk.dir=$sdk" >android/local.properties
bash build/android.sh --nur-bindungen >/dev/null
cd android
./gradlew -q --console=plain :app:compileDebugAndroidTestKotlin :app:testDebugUnitTest
