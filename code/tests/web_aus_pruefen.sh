#!/usr/bin/env bash
# Guard (FE-08, AU-47): the web client stays off for good. Fails if a server route, the image,
# compose or a build/deploy script could build or serve web/ again. Optional argument: code root.
set -uo pipefail
cd "${1:-$(dirname "$0")/..}" || exit 2
for ort in crates/server/src crates/server/Cargo.toml Dockerfile .dockerignore compose.yaml \
  scripts build cloudflare tor; do
  [ -e "$ort" ] || { echo "Guard path missing: $ort"; exit 2; }
done
fehler=0
melden() { [ -z "$2" ] || { echo "$1:"; echo "$2"; fehler=1; }; }
# Drops comment lines from `grep -n` output with file names.
ohne_kommentar() { grep -vE '^[^:]+:[0-9]+:[[:space:]]*(//|#)'; }

# Server: only the pages compiled in from seiten/, no files from disk.
melden "Server can serve files from disk" "$(grep -rnE \
  'ServeDir|ServeFile|CHAT_WEB|rust_embed|RustEmbed|include_dir!|include_(str|bytes)!\([^)]*web/' \
  crates/server/src | ohne_kommentar)"
melden "Static file crate in the server" "$(grep -nHE \
  'tower-http.*"fs"|rust-embed|include_dir' crates/server/Cargo.toml Cargo.toml | ohne_kommentar)"

# Image and compose: web/ is neither in the build context nor copied or mounted.
grep -qxE '/?web/?' .dockerignore || melden ".dockerignore" "web is not excluded"
melden ".dockerignore re-includes web" "$(grep -nE '^!/?web' .dockerignore)"
melden "Image or compose uses web/ or the whole folder" "$(grep -nHE \
  '^[[:space:]]*(COPY|ADD)[[:space:]]+(--[^ ]+[[:space:]]+)*(\./?|(\./)?web(/[^ ]*)?)[[:space:]]|(\./|context: *)web([/:[:space:]]|$)' \
  Dockerfile tor/Dockerfile compose.yaml | ohne_kommentar)"

# Build: no web build in scripts, workflows or the web package itself.
skripte=(scripts build cloudflare tor)
for ort in werkzeuge ../.github ../projekt.yaml; do [ -e "$ort" ] && skripte+=("$ort"); done
melden "Script builds the web client" "$(grep -rnIE \
  'vite build|npm.*(--prefix|-C)[ =]*[^ ]*web|cd [^ ]*web([/" ;&]|$)|web/dist|--target web' \
  "${skripte[@]}" | ohne_kommentar)"
if [ -d web ]; then
  melden "web/package.json has a build or dev script" "$(grep -nE \
    '^[[:space:]]*"(kern|dev|build|preview|start)":|vite (build|dev|preview)' web/package.json)"
  grep -q 'process.env.VITEST) throw' web/vite.config.ts ||
    melden "web/vite.config.ts" "build lock removed"
  melden "Extra Vite config" "$(find web -maxdepth 1 -name 'vite.*.config.*')"
fi
exit "$fehler"
