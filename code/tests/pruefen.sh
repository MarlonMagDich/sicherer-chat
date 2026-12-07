#!/usr/bin/env bash
# All checks of Sicherer Chat (run from code/). Quiet: one line per step, output only on failure.
set -uo pipefail
cd "$(dirname "$0")/.."
[ -f "$HOME/.cargo/env" ] && . "$HOME/.cargo/env"

protokoll="$(mktemp -d)"
trap 'rm -rf "$protokoll"' EXIT
fehler=0

schritt() {
  local name="$1"; shift
  local datei="$protokoll/${name//[^a-z0-9]/_}.log"
  if "$@" >"$datei" 2>&1; then
    echo "ok     $name"
  else
    echo "FEHLER $name"
    tail -n 60 "$datei"
    fehler=1
  fi
}

knotenpaket="$protokoll/pkg-node"
schritt "cargo fmt" cargo fmt --all --check
schritt "cargo clippy" cargo clippy --workspace --all-targets --locked -- -D warnings
schritt "cargo clippy wasm32" cargo clippy -p kern --target wasm32-unknown-unknown --locked -- -D warnings
schritt "cargo test" cargo test --workspace --locked -q
schritt "wasm-pack web" wasm-pack build crates/kern --release --target web \
  --out-dir ../../web/src/kern/pkg --no-pack
schritt "wasm-pack nodejs" wasm-pack build crates/kern --release --target nodejs \
  --out-dir "$knotenpaket" --no-pack
schritt "kern wasm (node)" node crates/kern/tests/kern_node.mjs "$knotenpaket"
schritt "npm ci" npm --prefix web ci --no-audit --no-fund
# The contact tests (web/src/lib/kontakte.server.test.ts) run against the debug server binary.
schritt "cargo build server" cargo build -p server --locked -q
schritt "npm test" npm --prefix web test --silent
schritt "npm run check" npm --prefix web run check --silent
schritt "npm run build" npm --prefix web run build --silent
# CSP headers, no inline script/style, no eval in dist (BA-10; replaces the inline-script grep).
schritt "csp" bash tests/csp.sh
# Supply chain (BA-13): RUSTSEC advisories, licenses/sources (deny.toml), npm runtime deps.
for werkzeug in cargo-audit@0.23.0 cargo-deny@0.22.3; do
  command -v "${werkzeug%@*}" >/dev/null || cargo install --locked "$werkzeug" >/dev/null 2>&1
done
schritt "cargo audit" cargo audit --deny warnings --ignore RUSTSEC-2026-0173
schritt "cargo deny" cargo deny --locked check
schritt "npm audit" npm --prefix web audit --omit=dev

exit "$fehler"
