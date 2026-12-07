#!/usr/bin/env bash
# Signs the web build of the current HEAD for production (BA-11). Run on the Werkstatt host from code/
# after every change under web/ or crates/kern/ (and before `werkstatt deployen`), then commit release/.
#
#   1. git archive HEAD → LXC, build/Dockerfile.build there (pinned, reproducible) → dist back here
#   2. werkzeuge/release.mjs signieren with RELEASE_GEHEIM from the vault (never leaves this host)
#   3. release/manifest.sig.json + release/versionen.json; the production Dockerfile rebuilds the
#      dist and refuses to start a build that does not match this manifest.
set -euo pipefail
cd "$(dirname "$0")/.."

ziel="root@$(werkstatt-zugang wert ssh-deploy host)"
arbeit="$(mktemp -d)"
agent=""
aufraeumen() {
  rm -rf "$arbeit"
  [ -n "$agent" ] && ssh-agent -k >/dev/null 2>&1 || true
}
trap aufraeumen EXIT

eval "$(ssh-agent -s)" >/dev/null
agent=1
{ werkstatt-zugang wert ssh-deploy schluessel; echo; } | ssh-add -q -
ssh_() { ssh -o LogLevel=ERROR -o BatchMode=yes "$ziel" "$@"; }

[ -z "$(git status --porcelain -- web crates build Cargo.lock)" ] || { echo "uncommitted changes in web/crates/build" >&2; exit 1; }
commit="$(git rev-parse HEAD)"
entfernt="/root/release-bau"
echo "building $(git rev-parse --short HEAD) on the LXC …"
ssh_ "rm -rf $entfernt && mkdir -p $entfernt/quelle"
git archive HEAD | ssh_ "tar -x -C $entfernt/quelle"
ssh_ "cd $entfernt/quelle && docker build -q -f build/Dockerfile.build --build-arg SOURCE_DATE_EPOCH=0 \
  --output type=local,dest=$entfernt/dist . >/dev/null"
mkdir -p "$arbeit/dist"
ssh_ "tar -C $entfernt/dist -c ." | tar -x -C "$arbeit/dist"
ssh_ "rm -rf $entfernt"

[ -f web/src/kern/pkg/kern.js ] || { echo "web/src/kern/pkg missing: run build/bauen.sh once" >&2; exit 1; }
RELEASE_GEHEIM="$(werkstatt-zugang wert release-signatur privat)" RELEASE_DIST="$arbeit/dist" \
  RELEASE_COMMIT="$commit" node werkzeuge/release.mjs signieren
RELEASE_DIST="$arbeit/dist" node werkzeuge/release.mjs pruefen
mkdir -p release
cp "$arbeit/dist/manifest.sig.json" "$arbeit/dist/versionen.json" release/
echo "release/ updated – commit it, then werkstatt deployen"
