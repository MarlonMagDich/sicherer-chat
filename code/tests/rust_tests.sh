#!/usr/bin/env bash
# All Rust tests of the workspace (run from code/), in two lanes: `signale_reparatur` alone takes
# as long as the rest together (BA-35: gate limit 20 min). Extra arguments go to the test binaries.
set -uo pipefail
LANG_LAUFEND=signale_reparatur
cargo test --workspace --locked -q --no-run || exit 1

# Every other test file, collected from the disk so that new ones are never left out.
rest=()
for name in $(basename -s .rs crates/*/tests/*.rs | sort -u); do
  [ "$name" = "$LANG_LAUFEND" ] || rest+=(--test "$name")
done

ausgabe="$(mktemp)"
trap 'rm -f "$ausgabe"' EXIT
cargo test --workspace --locked -q --test "$LANG_LAUFEND" -- "$@" >"$ausgabe" 2>&1 &
lang=$!
rc=0
cargo test --workspace --locked -q --no-fail-fast --lib --bins "${rest[@]}" -- "$@" || rc=1
cargo test --workspace --locked -q --doc -- "$@" || rc=1
wait "$lang" || rc=1
cat "$ausgabe"
exit "$rc"
