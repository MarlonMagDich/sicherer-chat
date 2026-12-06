#!/usr/bin/env bash
# Reproducibility check (BA-10 T05): builds the committed tree (HEAD) twice from scratch in two
# different directories and compares the SHA-256 of every file in web/dist. Uses the container
# build (build/Dockerfile.build) when docker or podman exists, else build/bauen.sh natively.
# Slow (two full release builds); not part of tests/pruefen.sh.
set -euo pipefail
cd "$(dirname "$0")/.."

arbeit="$(mktemp -d)"
trap 'rm -rf "$arbeit"' EXIT
epoche="$(git log -1 --format=%ct)"
laufzeit="$(command -v docker || command -v podman || true)"

bauen() {
  local ziel="$1"
  mkdir -p "$ziel/quelle"
  git archive HEAD | tar -x -C "$ziel/quelle"
  if [ -n "$laufzeit" ]; then
    "$laufzeit" build --no-cache -f build/Dockerfile.build --build-arg SOURCE_DATE_EPOCH="$epoche" \
      --output "type=local,dest=$ziel/dist" "$ziel/quelle"
  else
    SOURCE_DATE_EPOCH="$epoche" bash "$ziel/quelle/build/bauen.sh"
    mv "$ziel/quelle/web/dist" "$ziel/dist"
  fi
  (cd "$ziel/dist" && find . -type f -print0 | sort -z | xargs -0 sha256sum) > "$ziel.sha256"
}

echo "Build 1 ($(git rev-parse --short HEAD), ${laufzeit:-native})"
bauen "$arbeit/a" > "$arbeit/a.log" 2>&1 || { tail -n 40 "$arbeit/a.log"; exit 1; }
echo "Build 2"
bauen "$arbeit/zweiter-bau-anderer-pfad" > "$arbeit/b.log" 2>&1 || { tail -n 40 "$arbeit/b.log"; exit 1; }

if diff -u "$arbeit/a.sha256" "$arbeit/zweiter-bau-anderer-pfad.sha256"; then
  echo "reproducible: $(wc -l < "$arbeit/a.sha256") files identical"
  cat "$arbeit/a.sha256"
else
  echo "NOT reproducible (see diff above)"
  exit 1
fi
