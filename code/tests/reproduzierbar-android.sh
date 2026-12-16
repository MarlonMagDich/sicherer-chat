#!/usr/bin/env bash
# BA-25 review: two independent release builds of the same commit must give the same APK and AAB
# checksums. Each build runs in its own checkout under a different path (catches leaked paths)
# with its own Rust target dir. With `--docker` both run in the pinned image build/Dockerfile.android.
# Usage (from code/): bash tests/reproduzierbar-android.sh [--docker] [commit]   (default HEAD)
set -euo pipefail
cd "$(dirname "$0")/.."
docker=0
if [ "${1:-}" = "--docker" ]; then docker=1; shift; fi
ref="$(git rev-parse "${1:-HEAD}")"
wurzel="$(git rev-parse --show-toplevel)"
# On disk, not in /tmp (often a small tmpfs): each build needs several GB of Rust and Gradle output.
arbeit="$(mktemp -d "${REPRO_ORDNER:-/var/tmp}/repro-android.XXXXXX")"
aufraeumen() {
  for d in a bb; do git -C "$wurzel" worktree remove --force "$arbeit/$d" 2>/dev/null || true; done
  rm -rf "$arbeit"
}
trap aufraeumen EXIT

if [ "$docker" = 1 ]; then
  docker build -q -t sicherer-chat-android -f build/Dockerfile.android build >/dev/null
fi
export VERSION_CODE="${VERSION_CODE:-$(git rev-list --count "$ref")}"
for d in a bb; do
  git -C "$wurzel" worktree add -q --detach "$arbeit/$d" "$ref"
  echo "Build $d: $arbeit/$d" >&2
  if [ "$docker" = 1 ]; then
    docker run --rm --user "$(id -u):$(id -g)" -e VERSION_CODE -e HOME=/tmp \
      -e FCM_PROJEKT -e FCM_APP_ID -e FCM_API_KEY -e FCM_ABSENDER -e INTEGRITY_PROJEKT \
      -v "$arbeit/$d:/src" -v "$wurzel/.git:$wurzel/.git:ro" -w /src/code sicherer-chat-android \
      bash build/android_release.sh /src/aus >"$arbeit/$d.log" 2>&1 || { tail -30 "$arbeit/$d.log" >&2; exit 1; }
    mv "$arbeit/$d/aus" "$arbeit/aus-$d"
  else
    (cd "$arbeit/$d/code" && bash build/android_release.sh "$arbeit/aus-$d") >"$arbeit/$d.log" 2>&1 ||
      { tail -30 "$arbeit/$d.log" >&2; exit 1; }
  fi
done

a="$(grep -v '^#' "$arbeit/aus-a/pruefsummen.txt")"
b="$(grep -v '^#' "$arbeit/aus-bb/pruefsummen.txt")"
echo "$a"
if [ "$a" = "$b" ]; then
  echo "reproduzierbar: ja (2 Builds, gleiche Prüfsummen)"
else
  echo "reproduzierbar: NEIN (Ausgaben: ${REPRO_ORDNER:-/var/tmp}/repro-android-letzter)" >&2
  rm -rf "${REPRO_ORDNER:-/var/tmp}/repro-android-letzter" && mkdir -p "${REPRO_ORDNER:-/var/tmp}/repro-android-letzter"
  cp -r "$arbeit/aus-a" "$arbeit/aus-bb" "${REPRO_ORDNER:-/var/tmp}/repro-android-letzter/"
  echo "$b" >&2
  for f in "$arbeit"/aus-a/*.apk "$arbeit"/aus-a/*.aab; do
    python3 -I build/apk_vergleichen.py zwei "$f" "$arbeit/aus-bb/$(basename "$f")" | head -40 >&2 || true
  done
  exit 1
fi
