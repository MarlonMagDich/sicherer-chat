#!/usr/bin/env bash
# Reproducible Android release build (BA-25 T06): unsigned universal APK and unsigned AAB plus
# pruefsummen.txt. Signing (upload key) happens afterwards and never changes the checked content.
# Usage (from code/): bash build/android_release.sh [ausgabe-ordner]
#   Pinned toolchain: build/Dockerfile.android (source mounted at /src). Natively it is
#   reproducible as long as the same versions are installed (see docs/wissen.md).
# Build inputs that end up in the APK (not secret, they are readable in every APK): FCM_PROJEKT,
# FCM_APP_ID, FCM_API_KEY, FCM_ABSENDER, INTEGRITY_PROJEKT, CHAT_PASSKEYS; they are listed in
# pruefsummen.txt so anyone can rebuild with the same values. VERSION_CODE defaults to the number
# of commits (needs the full history; set it explicitly for a source archive).
set -euo pipefail
cd "$(dirname "$0")/.."
[ -f "$HOME/.cargo/env" ] && . "$HOME/.cargo/env"
quelle="$(pwd)"
aus="$(mkdir -p "${1:-android/app/build/veroeffentlichung}" && cd "${1:-android/app/build/veroeffentlichung}" && pwd)"

export TZ=UTC LC_ALL=C.UTF-8
export SOURCE_DATE_EPOCH="${SOURCE_DATE_EPOCH:-$(git log -1 --format=%ct 2>/dev/null || echo 0)}"
export VERSION_CODE="${VERSION_CODE:-$(git rev-list --count HEAD)}"
commit="$(git rev-parse HEAD 2>/dev/null || echo unbekannt)"

# No build path may reach the binaries: remap source, cargo and rustup homes, no debug info.
cargo_home="$(cd "${CARGO_HOME:-$HOME/.cargo}" && pwd -P)"
rustup_home="$(cd "${RUSTUP_HOME:-$HOME/.rustup}" && pwd -P)"
# Fixed target dir, independent of the checkout path: vendored OpenSSL compiles its install dir
# (inside the target dir) into libklient.so as a C string, which no remap flag reaches. Wiped per
# build, so two builds never share output. Docker: the same path inside the container.
export CARGO_TARGET_DIR="${ANDROID_RELEASE_ZIEL:-/var/tmp/sicherer-chat-android-release}"
rm -rf "$CARGO_TARGET_DIR"
export RUSTFLAGS="--remap-path-prefix=$cargo_home=/cargo --remap-path-prefix=$rustup_home=/rustup --remap-path-prefix=$quelle=/src/code -C debuginfo=0"
export CARGO_PROFILE_RELEASE_DEBUG=0

sdk="${ANDROID_HOME:-$HOME/android-sdk}"
[ -f android/local.properties ] || echo "sdk.dir=$sdk" >android/local.properties
ANDROID_ABIS="arm64-v8a x86_64" bash build/android.sh >/dev/null

cd android
# Retry only when a download failed (repository briefly unreachable), never on real build errors.
gradle_log="$(mktemp)"
for versuch in 1 2 3; do
  if ./gradlew --no-daemon --no-build-cache --console=plain -q \
    -PVERSION_CODE="$VERSION_CODE" :app:assembleRelease :app:bundleRelease 2>&1 | tee "$gradle_log"; then
    break
  fi
  if [ "$versuch" = 3 ] || ! grep -qiE 'could not (resolve|get|download|head)|was not found in any of the following sources' "$gradle_log"; then
    exit 1
  fi
  echo "Download failed, retry $versuch/2 in $((versuch * 60)) s" >&2
  sleep $((versuch * 60))
done
rm -f "$gradle_log"
apk=app/build/outputs/apk/release/app-release-unsigned.apk
aab=app/build/outputs/bundle/release/app-release.aab
[ -f "$apk" ] && [ -f "$aab" ] || { echo "Release-Ausgaben fehlen ($apk, $aab)" >&2; exit 1; }
name="$(sed -n 's/.*versionName = "\(.*\)".*/\1/p' app/build.gradle.kts | head -1)"
cp "$apk" "$aus/sicherer-chat-$name-$VERSION_CODE-unsigned.apk"
cp "$aab" "$aus/sicherer-chat-$name-$VERSION_CODE-unsigned.aab"
cd "$aus"
{
  echo "# Sicherer Chat Android $name (versionCode $VERSION_CODE), commit $commit"
  echo "# Rebuild: docs/wissen.md „Android: reproducible build“; compare: build/apk_vergleichen.py"
  for v in FCM_PROJEKT FCM_APP_ID FCM_API_KEY FCM_ABSENDER INTEGRITY_PROJEKT CHAT_PASSKEYS; do
    echo "# $v=${!v:-}"
  done
  sha256sum "sicherer-chat-$name-$VERSION_CODE-unsigned.apk" "sicherer-chat-$name-$VERSION_CODE-unsigned.aab"
} >pruefsummen.txt
# Printed without FCM_API_KEY only because CI masks it as "***" (it is a GitHub secret there);
# the file keeps it, it is public in the APK anyway.
cat pruefsummen.txt | grep -v '^# FCM_API_KEY'
