#!/usr/bin/env bash
# All Rust tests of the workspace (run from code/), in two lanes: `signale_reparatur` alone takes
# as long as the rest together (BA-35: gate limit 20 min). Extra arguments go to the test binaries.
set -uo pipefail
LANG_LAUFEND=signale_reparatur
cargo test --workspace --locked -q --no-run || exit 1

# Every other test target as cargo sees it (also tests/<name>/main.rs and [[test]] paths),
# so that new ones are never left out.
ziele="$(cargo metadata --no-deps --locked --format-version 1 |
  jq -r '.packages[].targets[] | select(.kind | index("test")) | .name' | sort -u)" || exit 1
grep -qx "$LANG_LAUFEND" <<<"$ziele" || { echo "error: test target $LANG_LAUFEND not found"; exit 1; }
rest=()
for name in $ziele; do
  [ "$name" = "$LANG_LAUFEND" ] || rest+=(--test "$name")
done

ausgabe="$(mktemp)"
rest_ausgabe="$(mktemp)"
trap 'rm -f "$ausgabe" "$rest_ausgabe"' EXIT
cargo test --workspace --locked -q --test "$LANG_LAUFEND" -- "$@" >"$ausgabe" 2>&1 &
lang=$!
rc=0
{
  cargo test --workspace --locked -q --no-fail-fast --lib --bins "${rest[@]}" -- "$@" || rc=1
  cargo test --workspace --locked -q --doc -- "$@" || rc=1
} >"$rest_ausgabe" 2>&1
wait "$lang" || rc=1
cat "$rest_ausgabe" "$ausgabe"
# pruefen.sh shows only the last 60 lines: name the failures of both lanes at the very end.
if [ "$rc" != 0 ]; then
  echo "== failed Rust tests =="
  # FE-12: first SQLCipher errors (page number) and the verdict on the store file.
  grep -hE "hmac check failed|error decrypting|TRESOR-DIAGNOSE" "$rest_ausgabe" "$ausgabe" | grep -v 'pgno=1$\|page 1 data' | head -n 6 | cut -c 1-400
  grep -hE -A3 "panicked at|^error|^test result: FAILED" "$rest_ausgabe" "$ausgabe" | tail -n 50
fi
exit "$rc"
