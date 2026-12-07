#!/usr/bin/env bash
# Signs the web build of the current HEAD for production (BA-11). Run on the Werkstatt host from code/
# after every change under web/ or crates/kern/ (and before `werkstatt deployen`), then commit
# release/ and versionen.json.
#
#   1. two independent builds of `git archive HEAD`: natively here (build/bauen.sh) and on the LXC
#      (build/Dockerfile.build, pinned image). The production host alone can never get a dist
#      signed (PD3-01): signing refuses unless both builds are byte-identical.
#   2. werkzeuge/release.mjs signieren on the LOCAL dist with RELEASE_GEHEIM from the vault
#      (the key never leaves this host)
#   3. release/manifest.sig.json + release/versionen.json for the production Dockerfile (which
#      rebuilds the dist and refuses a build that does not match the manifest), and the version
#      recorded in versionen.json (a version is never signed twice with another manifest, PD3-02).
#   After the source commit is on GitHub: RELEASE_DIST=<dist> node werkzeuge/release.mjs
#   veroeffentlichen creates the GitHub release with the hash list (`--github` does this here).
set -euo pipefail
cd "$(dirname "$0")/.."

[ -z "$(git status --porcelain -- web crates build Cargo.lock rust-toolchain.toml)" ] ||
  { echo "uncommitted changes in web/crates/build" >&2; exit 1; }
[ -f web/src/kern/pkg/kern.js ] || { echo "web/src/kern/pkg missing: run build/bauen.sh once" >&2; exit 1; }

HOST="$(werkstatt-zugang wert ssh-deploy host)"
arbeit="$(mktemp -d)"
aufraeumen() {
  rm -rf "$arbeit"
  ssh-agent -k >/dev/null 2>&1 || true
}
trap aufraeumen EXIT
eval "$(ssh-agent -s)" >/dev/null
ssh-add -q - <<<"$(werkstatt-zugang wert ssh-deploy schluessel)" 2>/dev/null
ssh_() { ssh -o LogLevel=ERROR -o BatchMode=yes -o StrictHostKeyChecking=yes "root@$HOST" "$@"; }

commit="$(git rev-parse HEAD)"
entfernt="/root/release-bau"
mkdir -p "$arbeit/lokal" "$arbeit/lxc"
git archive HEAD | tar -x -C "$arbeit/lokal"

echo "building $(git rev-parse --short HEAD) here and on the LXC (parallel) …"
(
  ssh_ "rm -rf $entfernt && mkdir -p $entfernt/quelle"
  git archive HEAD | ssh_ "tar -x -C $entfernt/quelle"
  ssh_ "cd $entfernt/quelle && docker build -q -f build/Dockerfile.build --build-arg SOURCE_DATE_EPOCH=0 \
    --output type=local,dest=$entfernt/dist . >/dev/null"
  ssh_ "tar -C $entfernt/dist -c ." | tar -x -C "$arbeit/lxc"
  ssh_ "rm -rf $entfernt"
) >"$arbeit/lxc.log" 2>&1 &
lxc_pid=$!
SOURCE_DATE_EPOCH=0 bash "$arbeit/lokal/build/bauen.sh" >"$arbeit/lokal.log" 2>&1 ||
  { tail -n 30 "$arbeit/lokal.log" >&2; exit 1; }
wait "$lxc_pid" || { tail -n 30 "$arbeit/lxc.log" >&2; exit 1; }

hashes() { (cd "$1" && find . -type f -print0 | sort -z | xargs -0 sha256sum); }
if ! diff <(hashes "$arbeit/lokal/web/dist") <(hashes "$arbeit/lxc") >"$arbeit/diff.txt"; then
  echo "REFUSED: the LXC build differs from the local build – not signing:" >&2
  cat "$arbeit/diff.txt" >&2
  exit 1
fi
echo "builds identical: $(hashes "$arbeit/lxc" | wc -l) files"

dist="$arbeit/lokal/web/dist"
RELEASE_GEHEIM="$(werkstatt-zugang wert release-signatur privat)" RELEASE_DIST="$dist" \
  RELEASE_COMMIT="$commit" node werkzeuge/release.mjs signieren
RELEASE_DIST="$dist" RELEASE_COMMIT="$commit" node werkzeuge/release.mjs veroeffentlichen --nur-liste
mkdir -p release
cp "$dist/manifest.sig.json" "$dist/versionen.json" release/
if [[ "${1:-}" == "--github" ]]; then
  RELEASE_DIST="$dist" RELEASE_COMMIT="$commit" node werkzeuge/release.mjs veroeffentlichen
fi
echo "release/ and versionen.json updated – commit them, then werkstatt deployen"
