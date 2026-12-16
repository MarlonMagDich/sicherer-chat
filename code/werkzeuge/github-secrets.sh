#!/usr/bin/env bash
# Copies vault values into GitHub Actions secrets (D-21, BA-14 T07, BA-25 T07). Values go from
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
	# Android (BA-25/T07): upload key (PKCS12, alias in field benutzer), Play upload service
	# account, Firebase client values and the Play Integrity project number (built into the app,
	# not secret – they are readable in every APK – but kept with their entries).
	"ANDROID_KEYSTORE_B64 android-upload-schluessel keystore"
	"ANDROID_KEYSTORE_PASSWORT android-upload-schluessel passwort"
	"ANDROID_KEY_ALIAS android-upload-schluessel benutzer"
	"PLAY_DIENSTKONTO_JSON play-dienstkonto-datei json"
	"FCM_PROJEKT fcm-dienstkonto project"
	"FCM_APP_ID fcm-dienstkonto app_id"
	"FCM_API_KEY fcm-dienstkonto api_key"
	"FCM_ABSENDER fcm-dienstkonto absender"
	"INTEGRITY_PROJEKT play-integrity projekt_nummer"
	# iOS (BA-23/T08): shared entries (admin, 09.12.2026); App Store Connect team key + team id;
	# p8 is stored on one line and rebuilt to PEM (pem_neu) on the way.
	"APPLE_TEAM_ID gemeinsam/apple-team team_id"
	"ASC_KEY_ID gemeinsam/app-store-connect key_id"
	"ASC_ISSUER_ID gemeinsam/app-store-connect issuer_id"
	"ASC_KEY_P8 gemeinsam/app-store-connect p8"
	# Manual App Store signing (werkzeuge/ios-verteilung.sh): distribution certificate as p12.
	"IOS_P12_B64 ios-verteilung-p12 passwort"
	"IOS_P12_PASSWORT ios-verteilung passwort"
)

if [[ "${1:-}" == "--rauchtest" ]]; then
	HOST="$(werkstatt-zugang wert ssh-deploy host)"
	eval "$(ssh-agent -s)" >/dev/null
	trap 'ssh-agent -k >/dev/null 2>&1 || true' EXIT
	ssh-add -q - <<<"$(werkstatt-zugang wert ssh-deploy schluessel)" 2>/dev/null
	ssh -o BatchMode=yes "root@${HOST}" \
		'cd /opt/sicherer-chat && for i in 1 2; do docker compose exec -T server /app/server einladung; done' |
		paste -sd, - | gh secret set RAUCHTEST_EINLADUNGEN -R "$REPO"
	echo "set RAUCHTEST_EINLADUNGEN (2 fresh invites)"
	exit 0
fi

if [[ "${1:-}" == "--pruefen" ]]; then
	gh secret list -R "$REPO" | cut -f1
	exit 0
fi

# One-line PEM (web field strips newlines) -> proper PEM: strip markers and whitespace, 64-char lines.
pem_neu() {
	local b64
	b64="$(sed -E 's/-----(BEGIN|END) [A-Z ]+-----//g' | tr -d ' \t\r\n')"
	printf -- '-----BEGIN PRIVATE KEY-----\n%s\n-----END PRIVATE KEY-----\n' "$(fold -w64 <<<"$b64")"
}

vorhanden="$(werkstatt-zugang liste 2>/dev/null)"
for z in "${ZUORDNUNG[@]}"; do
	read -r name eintrag feld <<<"$z"
	if ! grep -qE "(^|/)${eintrag} " <<<"$vorhanden"; then
		echo "skipped $name: vault entry $eintrag missing"
		continue
	fi
	if ! grep -E "(^|/)${eintrag} " <<<"$vorhanden" | grep -qE "Felder:.*[ ,]${feld}\*?(,|$)"; then
		echo "skipped $name: field $feld missing in $eintrag"
		continue
	fi
	if [[ "$feld" == p8 ]]; then
		werkstatt-zugang wert "$eintrag" "$feld" | pem_neu | gh secret set "$name" -R "$REPO"
	else
		werkstatt-zugang wert "$eintrag" "$feld" | gh secret set "$name" -R "$REPO"
	fi
	echo "set $name (from $eintrag/$feld)"
done
