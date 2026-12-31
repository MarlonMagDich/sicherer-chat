#!/usr/bin/env bash
# All checks of Sicherer Chat (run from code/). Quiet: one line per step, output only on failure.
set -uo pipefail
cd "$(dirname "$0")/.."
[ -f "$HOME/.cargo/env" ] && . "$HOME/.cargo/env"
# /tmp (tmpfs) is often nearly full → server tests fail with speicher_voll; use disk-backed temp.
export TMPDIR="${TMPDIR_PRUEFEN:-$PWD/target/tmp}"
mkdir -p "$TMPDIR"

# FE-12: a store read error in the tests leaves a copy and a verdict here (kept after the run).
export TRESOR_DIAGNOSE="$PWD/target/tresor-diagnose"

protokoll="$(mktemp -d)"
# BA-35: the Rust tests mostly wait for fsync on the shared disk (2.5x the time, gate limit 20 min);
# run them on tmpfs while it has room (server needs 1 GiB free), otherwise on disk as before.
testtmp="$TMPDIR"
if [ "$(df --output=avail -k /dev/shm 2>/dev/null | tail -n 1)" -gt $((3 * 1024 * 1024)) ] 2>/dev/null; then
  testtmp="$(mktemp -d /dev/shm/pruefen.XXXXXX)" || testtmp="$TMPDIR"
fi
aufraeumen() {
  rm -rf "$protokoll"
  [ "$testtmp" = "$TMPDIR" ] || rm -rf "$testtmp"
}
trap aufraeumen EXIT
fehler=0

schritt() {
  local name="$1"; shift
  local datei="$protokoll/${name//[^a-z0-9]/_}.log" beginn=$SECONDS
  if "$@" >"$datei" 2>&1; then
    echo "ok     $name ($((SECONDS - beginn)) s)"
  else
    echo "FEHLER $name ($((SECONDS - beginn)) s)"
    tail -n 60 "$datei"
    fehler=1
  fi
}

schritt "produktname" bash tests/name_pruefen.sh
schritt "web-client aus" bash tests/web_aus_pruefen.sh
schritt "dump vor dem rollout" bash tests/dump_test.sh
schritt "apple erst nach android" python3 tests/apple_start_pruefen.py
schritt "apple freigabe" python3 tests/apple_freigabe_test.py
knotenpaket="$protokoll/pkg-node"
schritt "cargo fmt" cargo fmt --all --check
schritt "cargo clippy" cargo clippy --workspace --all-targets --locked -- -D warnings
schritt "cargo clippy wasm32" cargo clippy -p kern --target wasm32-unknown-unknown --locked -- -D warnings
schritt "cargo test" env TMPDIR="$testtmp" bash tests/rust_tests.sh
schritt "einladungsseite (chromium)" node tests/einladung_seite.mjs
schritt "wasm-pack nodejs" wasm-pack build crates/kern --release --target nodejs \
  --out-dir "$knotenpaket" --no-pack
schritt "kern wasm (node)" node crates/kern/tests/kern_node.mjs "$knotenpaket"
schritt "uniffi swift+kotlin" bash build/bindungen_pruefen.sh
schritt "ios logik + syntax" bash build/ios_pruefen.sh
schritt "android logik + bildschirme" bash build/android_pruefen.sh
# BA-17: the web client is off – no npm/Vite build, web tests or CSP dist check any more;
# web/ stays read-only as port reference until BA-19 ends (README).
# Supply chain (BA-13): RUSTSEC advisories, licenses/sources (deny.toml).
for werkzeug in cargo-audit@0.23.0 cargo-deny@0.22.3; do
  command -v "${werkzeug%@*}" >/dev/null || cargo install --locked "$werkzeug" >/dev/null 2>&1
done
# Ignores: see deny.toml. cargo audit also reads lockfile-only crates (optional Arti deps, not
# compiled): crypto-bigint 0.5.5 (0387, via elliptic-curve 0.13), bincode (0141), chrono (0543).
schritt "cargo audit" cargo audit --deny warnings --ignore RUSTSEC-2026-0173 --ignore RUSTSEC-2026-0502 --ignore RUSTSEC-2026-0374 \
	--ignore RUSTSEC-2023-0071 --ignore RUSTSEC-2024-0436 --ignore RUSTSEC-2026-0542 \
	--ignore RUSTSEC-2026-0387 --ignore RUSTSEC-2025-0141 --ignore RUSTSEC-2026-0543
schritt "cargo deny" cargo deny --locked check

exit "$fehler"
