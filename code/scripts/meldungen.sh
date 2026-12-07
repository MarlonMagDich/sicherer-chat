#!/usr/bin/env bash
# Reads the sealed reports from production and opens them locally (BA-14 T06).
#   scripts/meldungen.sh                 – show all reports
#   scripts/meldungen.sh loeschen <id>   – delete one after it was handled
# The report key (vault entry `meldestelle`) never leaves the Werkstatt host; the LXC only
# hands out ciphertext.
set -euo pipefail
cd "$(dirname "$0")/.."
for cmd in werkstatt-zugang ssh ssh-agent ssh-add node; do
	command -v "$cmd" >/dev/null || { echo "Missing: $cmd" >&2; exit 1; }
done
HOST="$(werkstatt-zugang wert ssh-deploy host)"
eval "$(ssh-agent -s)" >/dev/null
trap 'ssh-agent -k >/dev/null 2>&1 || true' EXIT
ssh-add -q - <<<"$(werkstatt-zugang wert ssh-deploy schluessel)" 2>/dev/null
SSH=(ssh -o BatchMode=yes "root@${HOST}")
SERVER=(cd /opt/sicherer-chat '&&' docker compose exec -T server server meldungen)

if [[ "${1:-}" == "loeschen" ]]; then
	[[ "${2:-}" =~ ^[0-9]+$ ]] || { echo "usage: $0 loeschen <id>" >&2; exit 2; }
	"${SSH[@]}" "${SERVER[@]}" loeschen "$2"
	exit 0
fi
"${SSH[@]}" "${SERVER[@]}" |
	MELDESTELLE_GEHEIM="$(werkstatt-zugang wert meldestelle passwort)" node werkzeuge/meldestelle.mjs oeffnen
