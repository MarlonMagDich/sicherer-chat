#!/usr/bin/env bash
# Test environment for app end-to-end and UI tests (BA-22/T10): a local server without
# attestation and Tor, plus the scripted chat partner `gegenstelle` (crates/klient/examples).
# Usage (from code/): bash build/testumgebung.sh <ordner> [port]
# Starts both in the background and writes <ordner>/umgebung with
#   CHAT_SERVER=http://127.0.0.1:<port>  CHAT_EINLADUNG=<invite for the app>
#   CHAT_KONTAKTCODE=<contact code of gegenstelle>  PIDS="<server> <gegenstelle>"
# Stop with: kill $PIDS (see the file).
set -euo pipefail
cd "$(dirname "$0")/.."
[ -f "$HOME/.cargo/env" ] && . "$HOME/.cargo/env"
ordner="$(mkdir -p "$1" && cd "$1" && pwd)"
port="${2:-18080}"
cargo build -p server --release --locked -q
cargo build -p klient --example gegenstelle --release --locked -q

export CHAT_DATEN="$ordner/daten" CHAT_ADRESSE="127.0.0.1:$port" CHAT_ATTESTIERUNG=aus \
  CHAT_REGISTRIERUNG=einladung CHAT_TOR_STANDARD=aus
mkdir -p "$CHAT_DATEN"
target/release/server >"$ordner/server.log" 2>&1 &
server=$!
for _ in $(seq 1 100); do
  curl -fsS "http://127.0.0.1:$port/api/gesundheit" >/dev/null 2>&1 && break
  sleep 0.2
done
curl -fsS "http://127.0.0.1:$port/api/gesundheit" >/dev/null
einladung_app="$(target/release/server einladung | tail -n 1 | awk '{print $NF}')"
einladung_gegen="$(target/release/server einladung | tail -n 1 | awk '{print $NF}')"

rm -f "$ordner/kontaktcode"
target/release/examples/gegenstelle "http://127.0.0.1:$port" "$einladung_gegen" "$ordner/kontaktcode" \
  >"$ordner/gegenstelle.log" 2>&1 &
gegen=$!
for _ in $(seq 1 300); do
  [ -s "$ordner/kontaktcode" ] && break
  kill -0 "$gegen" 2>/dev/null || { cat "$ordner/gegenstelle.log" >&2; exit 1; }
  sleep 0.2
done
[ -s "$ordner/kontaktcode" ] || { echo "gegenstelle: kein Kontaktcode" >&2; exit 1; }

cat >"$ordner/umgebung" <<EOF
CHAT_SERVER=http://127.0.0.1:$port
CHAT_EINLADUNG=$einladung_app
CHAT_KONTAKTCODE=$(cat "$ordner/kontaktcode")
PIDS="$server $gegen"
EOF
echo "Testumgebung: $ordner/umgebung"
