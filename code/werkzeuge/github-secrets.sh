#!/usr/bin/env bash
# Copies vault values into GitHub Actions secrets (D-21, BA-14 T07). Values go from
# `werkstatt-zugang wert` straight into `gh secret set` via stdin: never printed, never on disk,
# never in argv. Missing vault entries are skipped with a notice (the workflow then skips the
# step that needs them).
#   werkzeuge/github-secrets.sh            – set all available secrets
#   werkzeuge/github-secrets.sh --pruefen  – list which secrets exist on GitHub (names only)
#   werkzeuge/github-secrets.sh --rauchtest – mint 2 fresh single-use invites in production (valid
#                                             7 days) straight into RAUCHTEST_EINLADUNGEN (T09)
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
	# iOS (BA-23/T08): App Store Connect API key (role App Manager) + team id; cloud-managed signing.
	"APPLE_TEAM_ID apple-team team_id"
	"ASC_KEY_ID app-store-connect key_id"
	"ASC_ISSUER_ID app-store-connect issuer_id"
	"ASC_KEY_P8 app-store-connect p8"
)

if [[ "${1:-}" == "--rauchtest" ]]; then
	HOST="$(werkstatt-zugang wert ssh-deploy host)"
	eval "$(ssh-agent -s)" >/dev/null
	trap 'ssh-agent -k >/dev/null 2>&1 || true' EXIT
	ssh-add -q - <<<"$(werkstatt-zugang wert ssh-deploy schluessel)" 2>/dev/null
	ssh -o BatchMode=yes "root@${HOST}" \
		'cd /opt/sicherer-chat && for i in 1 2; do docker compose exec -T server server einladung; done' |
		paste -sd, - | gh secret set RAUCHTEST_EINLADUNGEN -R "$REPO"
	echo "set RAUCHTEST_EINLADUNGEN (2 fresh invites)"
	exit 0
fi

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
