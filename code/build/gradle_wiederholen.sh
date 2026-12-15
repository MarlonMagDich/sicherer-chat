#!/usr/bin/env bash
# Runs ./gradlew with the given arguments (from code/android) and retries up to twice, but only when
# a download failed (FE-03: plugin repositories are at times unreachable from CI). Build and test
# errors fail at once.
set -uo pipefail
log="$(mktemp)"
trap 'rm -f "$log"' EXIT
for versuch in 1 2 3; do
  ./gradlew "$@" 2>&1 | tee "$log" && exit 0
  if [ "$versuch" = 3 ] || ! grep -qiE 'could not (resolve|get|download|head)|was not found in any of the following sources' "$log"; then
    exit 1
  fi
  echo "Download failed, retry $versuch/2 in $((versuch * ${GRADLE_PAUSE:-60})) s" >&2
  sleep $((versuch * ${GRADLE_PAUSE:-60}))
done
