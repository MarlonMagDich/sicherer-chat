#!/usr/bin/env bash
# Copies vault values into GitHub Actions secrets (D-21, BA-14 T07). Values go from
# `werkstatt-zugang wert` straight into `gh secret set` via stdin: never printed, never on disk,
# never in argv. Missing vault entries are skipped with a notice (the workflow then skips the
# step that needs them).
#   werkzeuge/github-secrets.sh            – set all available secrets
#   werkzeuge/github-secrets.sh --pruefen  – list which secrets exist on GitHub (names only)
set -euo pipefail
REPO="MarlonMagDich/sicherer-chat"
for cmd in werkstatt-zugang gh; do
	command -v "$cmd" >/dev/null || { echo "Missing: $cmd" >&2; exit 1; }
done

# GitHub secret  ←  vault entry  field
ZUORDNUNG=(
	"ANDROID_KEYSTORE_B64 android-upload-schluessel keystore"
	"ANDROID_KEYSTORE_PASSWORT android-upload-schluessel passwort"
	"GOOGLE_SERVICES_JSON fcm-google-services json"
	"PLAY_DIENSTKONTO_JSON play-dienstkonto json"
)

if [[ "${1:-}" == "--pruefen" ]]; then
	gh secret list -R "$REPO" | cut -f1
	exit 0
fi

vorhanden="$(werkstatt-zugang liste 2>/dev/null)"
for z in "${ZUORDNUNG[@]}"; do
	read -r name eintrag feld <<<"$z"
	if ! grep -q "/${eintrag} " <<<"$vorhanden"; then
		echo "skipped $name: vault entry $eintrag missing"
		continue
	fi
	werkstatt-zugang wert "$eintrag" "$feld" | gh secret set "$name" -R "$REPO"
	echo "set $name (from $eintrag/$feld)"
done
