#!/usr/bin/env bash
# Test environment for app end-to-end and UI tests (BA-22/T10): a local server without
# attestation and Tor, plus the scripted chat partner `gegenstelle` (crates/klient/examples).
# Usage (from code/): bash build/testumgebung.sh <ordner> [port]
# Starts both in the background and writes <ordner>/umgebung with
#   CHAT_SERVER=http://127.0.0.1:<port>  CHAT_EINLADUNG=<invite for the app>
#   CHAT_KONTAKTCODE=<contact code of gegenstelle>  PIDS="<server> <gegenstelle>"
# With CHAT_GRUPPENPROBE=1 also the scripted group (crates/klient/examples/gruppenprobe.rs), plus
#   CHAT_EINLADUNG_GRUPPE=<invite for the app>  CHAT_KONTAKTCODE_GRUPPE=<contact code of anna>
# gegenstelle reports screenshot protection off (peer warning banner, BA-29).
# Stop with: kill $PIDS (see the file).
set -euo pipefail
cd "$(dirname "$0")/.."
[ -f "$HOME/.cargo/env" ] && . "$HOME/.cargo/env"
ordner="$(mkdir -p "$1" && cd "$1" && pwd)"
port="${2:-18080}"
cargo build -p server --release --locked -q
cargo build -p klient --example gegenstelle --release --locked -q

export CHAT_DATEN="$ordner/daten" CHAT_ADRESSE="127.0.0.1:$port" CHAT_ATTESTIERUNG=aus \
  CHAT_REGISTRIERUNG=einladung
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
# App Store screenshots (BA-23/T09): a second app account and the demo partner „lena“.
einladung_eintrag="$(target/release/server einladung | tail -n 1 | awk '{print $NF}')"
einladung_lena="$(target/release/server einladung | tail -n 1 | awk '{print $NF}')"

rm -f "$ordner/kontaktcode"
GEGENSTELLE_OHNE_SCHUTZ=1 target/release/examples/gegenstelle "http://127.0.0.1:$port" "$einladung_gegen" "$ordner/kontaktcode" \
  >"$ordner/gegenstelle.log" 2>&1 &
gegen=$!
for _ in $(seq 1 300); do
  [ -s "$ordner/kontaktcode" ] && break
  kill -0 "$gegen" 2>/dev/null || { cat "$ordner/gegenstelle.log" >&2; exit 1; }
  sleep 0.2
done
[ -s "$ordner/kontaktcode" ] || { echo "gegenstelle: kein Kontaktcode" >&2; exit 1; }

rm -f "$ordner/kontaktcode_lena"
GEGENSTELLE_NAME=lena GEGENSTELLE_VORFUEHRUNG=1 target/release/examples/gegenstelle \
  "http://127.0.0.1:$port" "$einladung_lena" "$ordner/kontaktcode_lena" >"$ordner/lena.log" 2>&1 &
lena=$!
for _ in $(seq 1 300); do
  [ -s "$ordner/kontaktcode_lena" ] && break
  kill -0 "$lena" 2>/dev/null || { cat "$ordner/lena.log" >&2; exit 1; }
  sleep 0.2
done
[ -s "$ordner/kontaktcode_lena" ] || { echo "lena: kein Kontaktcode" >&2; exit 1; }

gruppe=""
if [ "${CHAT_GRUPPENPROBE:-}" = 1 ]; then
  cargo build -p klient --example gruppenprobe --release --locked -q
  einladung() { target/release/server einladung | tail -n 1 | awk '{print $NF}'; }
  einladung_gruppe="$(einladung)"
  rm -f "$ordner/kontaktcode_gruppe"
  target/release/examples/gruppenprobe "http://127.0.0.1:$port" "$(einladung)" "$(einladung)" \
    "$ordner/kontaktcode_gruppe" >"$ordner/gruppenprobe.log" 2>&1 &
  gruppe=$!
  for _ in $(seq 1 300); do
    [ -s "$ordner/kontaktcode_gruppe" ] && break
    kill -0 "$gruppe" 2>/dev/null || { cat "$ordner/gruppenprobe.log" >&2; exit 1; }
    sleep 0.2
  done
  [ -s "$ordner/kontaktcode_gruppe" ] || { echo "gruppenprobe: kein Kontaktcode" >&2; exit 1; }
fi

cat >"$ordner/umgebung" <<EOF
CHAT_SERVER=http://127.0.0.1:$port
CHAT_EINLADUNG=$einladung_app
CHAT_KONTAKTCODE=$(cat "$ordner/kontaktcode")
CHAT_EINLADUNG_EINTRAG=$einladung_eintrag
CHAT_KONTAKTCODE_LENA=$(cat "$ordner/kontaktcode_lena")
PIDS="$server $gegen $lena $gruppe"
EOF
if [ -n "$gruppe" ]; then
  cat >>"$ordner/umgebung" <<EOF
CHAT_EINLADUNG_GRUPPE=$einladung_gruppe
CHAT_KONTAKTCODE_GRUPPE=$(cat "$ordner/kontaktcode_gruppe")
EOF
fi
echo "Testumgebung: $ordner/umgebung"
