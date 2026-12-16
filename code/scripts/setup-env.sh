#!/usr/bin/env bash
# Prepares /opt/sicherer-chat on LXC 114 and renders its secrets from the vault (BA-11 T04).
# Runs on the Werkstatt host. Never prints secret values. Idempotent.
#
# Usage: scripts/setup-env.sh [--kein-neustart]
#   --kein-neustart  only write the files, do not run `docker compose up -d`
#
# Writes on the LXC (all excluded from deploy via projekt.yaml `ausnahmen`):
#   daten/         owner 10001:10001 (container user "chat"), mode 700 – SQLite DB and blobs
#   .env           root, 600 – CHAT_VAPID_PRIVAT from vault entry vapid/privat (Web Push),
#                  CHAT_FCM_DIENSTKONTO (base64 of the JSON) from firebase-dienstkonto-datei/json,
#                  CHAT_PLAY_INTEGRITY_DIENSTKONTO from play-integrity-dienstkonto-datei/json, each
#                  if present (package from play-integrity/paket),
#                  CHAT_GERAETE_SCHLUESSEL from geraete-signatur/passwort; if present (BA-21):
#                  app-attest (apps), gemeinsam/apns-schluessel (p8,
#                  schluessel_id, team; topic fixed to the bundle id)
#   tunnel.token   owner 65532 (cloudflared user), mode 400 – vault entry cloudflare-tunnel/passwort
#   tor-daten/     owner 10002 (tor container user), mode 700; onion/hs_ed25519_secret_key (400)
#                  derived from vault entry tor-onion/passwort by scripts/tor-onion.sh (BA-20)
# The release public key needs no file: it is compiled into the web build
# (web/src/release-schluessel.ts) and the Dockerfile checks the dist against release/manifest.sig.json.
set -euo pipefail
umask 077

ZIEL="/opt/sicherer-chat"
NEUSTART=1

for arg in "$@"; do
	case "$arg" in
	--kein-neustart) NEUSTART=0 ;;
	-h | --hilfe | --help) sed -n '2,13p' "$0"; exit 0 ;;
	*) echo "Unknown option: $arg" >&2; exit 2 ;;
	esac
done

for cmd in werkstatt-zugang ssh ssh-agent ssh-add; do
	command -v "$cmd" >/dev/null || { echo "Missing: $cmd" >&2; exit 1; }
done
HOST="$(werkstatt-zugang wert ssh-deploy host)"

# Host key pinned in ~/.ssh/known_hosts of the Werkstatt user (PD3-04): a changed LXC key stops here.
# Private ssh-agent: the deploy key never touches the disk.
eval "$(ssh-agent -s)" >/dev/null
trap 'ssh-agent -k >/dev/null 2>&1 || true' EXIT
ssh-add -q - <<<"$(werkstatt-zugang wert ssh-deploy schluessel)" 2>/dev/null

SSH=(ssh -o BatchMode=yes -o LogLevel=ERROR -o StrictHostKeyChecking=yes "root@${HOST}")

"${SSH[@]}" "set -e; install -d -m 755 '$ZIEL'; install -d -o 10001 -g 10001 -m 700 '$ZIEL/daten'"
echo "daten/ ready on ${HOST}:${ZIEL} (owner 10001:10001, mode 700)."

{
	printf '# Rendered by scripts/setup-env.sh – do not edit, do not commit.\n'
	printf 'CHAT_VAPID_PRIVAT=%s\n' "$(werkstatt-zugang wert vapid privat)"
	# FCM push (BA-14): complete JSON key file of the Firebase service account (project mmd-chat01).
	# Optional: without it the server offers no `fcm` push.
	if werkstatt-zugang liste 2>/dev/null | grep -q '/firebase-dienstkonto-datei '; then
		printf 'CHAT_FCM_DIENSTKONTO=%s\n' "$(werkstatt-zugang wert firebase-dienstkonto-datei json | base64 -w0)"
	fi
	# Play Integrity (BA-21): its own account of the Cloud project the app requests tokens for
	# (play-integrity/projekt_nummer, not the Firebase project), without any role. Never the Play
	# release account (play-dienstkonto-datei). CHAT_ANDROID_PAKET only together with it: the server
	# would otherwise fall back to the FCM account, which Google refuses here (BA-25 T09).
	if werkstatt-zugang liste 2>/dev/null | grep -q '/play-integrity-dienstkonto-datei '; then
		printf 'CHAT_PLAY_INTEGRITY_DIENSTKONTO=%s\n' "$(werkstatt-zugang wert play-integrity-dienstkonto-datei json | base64 -w0)"
		printf 'CHAT_ANDROID_PAKET=%s\n' "$(werkstatt-zugang wert play-integrity paket)"
	fi
	# Device confirmations (BA-21): the apps pin the matching public key.
	printf 'CHAT_GERAETE_SCHLUESSEL=%s\n' "$(werkstatt-zugang wert geraete-signatur passwort)"
	# Optional (BA-21): App Attest app ids and APNs from their entries' fields.
	if werkstatt-zugang liste 2>/dev/null | grep -q '/app-attest '; then
		printf 'CHAT_APPLE_APPS=%s\n' "$(werkstatt-zugang wert app-attest apps)"
	else
		# App Attest app id = <team id>.<bundle id> (shared entry gemeinsam/apple-team, BA-23).
		printf 'CHAT_APPLE_APPS=%s.de.marlonmagdich.chat\n' "$(werkstatt-zugang wert gemeinsam/apple-team team_id)"
	fi
	# APNs: shared team key gemeinsam/apns-schluessel (admin, 09.12.2026); p8 is stored on one line,
	# the server strips the PEM markers itself. Topic = bundle id (ios/project.yml), not in the entry.
	if werkstatt-zugang liste 2>/dev/null | grep -q '^gemeinsam/apns-schluessel '; then
		printf 'CHAT_APNS_SCHLUESSEL=%s\n' "$(werkstatt-zugang wert gemeinsam/apns-schluessel p8 | base64 -w0)"
		printf 'CHAT_APNS_SCHLUESSEL_ID=%s\n' "$(werkstatt-zugang wert gemeinsam/apns-schluessel schluessel_id)"
		printf 'CHAT_APNS_TEAM=%s\n' "$(werkstatt-zugang wert gemeinsam/apns-schluessel team)"
		printf 'CHAT_APNS_THEMA=%s\n' "de.marlonmagdich.chat"
	fi
} | "${SSH[@]}" "set -e; umask 077; cat > '$ZIEL/.env.neu'; grep -q '^CHAT_VAPID_PRIVAT=.' '$ZIEL/.env.neu'; chown root:root '$ZIEL/.env.neu'; chmod 600 '$ZIEL/.env.neu'; mv -f '$ZIEL/.env.neu' '$ZIEL/.env'"
echo ".env written (mode 600, CHAT_VAPID_PRIVAT$(werkstatt-zugang liste 2>/dev/null | grep -q "/firebase-dienstkonto-datei " && echo ", CHAT_FCM_DIENSTKONTO")$(werkstatt-zugang liste 2>/dev/null | grep -q "/play-integrity-dienstkonto-datei " && echo ", CHAT_PLAY_INTEGRITY_DIENSTKONTO"))."

# Tunnel token as a compose secret file, readable only by the cloudflared user.
werkstatt-zugang wert cloudflare-tunnel passwort | tr -d '\n' |
	"${SSH[@]}" "set -e; umask 077; cat > '$ZIEL/tunnel.token.neu'; test -s '$ZIEL/tunnel.token.neu'; chown 65532:65532 '$ZIEL/tunnel.token.neu'; chmod 400 '$ZIEL/tunnel.token.neu'; mv -f '$ZIEL/tunnel.token.neu' '$ZIEL/tunnel.token'"
echo "tunnel.token written (owner 65532, mode 400)."

# Onion service key (BA-20): stable address from the vault; tor derives public key and hostname.
# A changed key replaces hostname/public key so tor never serves a stale address.
bash "$(dirname "$0")/tor-onion.sh" schluessel |
	"${SSH[@]}" "set -e; umask 077; d='$ZIEL/tor-daten'; mkdir -p \"\$d/onion\"
		cat > \"\$d/onion/schluessel.neu\"; test \"\$(wc -c < \"\$d/onion/schluessel.neu\")\" = 96
		if ! cmp -s \"\$d/onion/schluessel.neu\" \"\$d/onion/hs_ed25519_secret_key\"; then
			rm -f \"\$d/onion/hs_ed25519_public_key\" \"\$d/onion/hostname\"
		fi
		mv -f \"\$d/onion/schluessel.neu\" \"\$d/onion/hs_ed25519_secret_key\"
		chmod 400 \"\$d/onion/hs_ed25519_secret_key\"; chmod 700 \"\$d\" \"\$d/onion\"
		chown -R 10002:10002 \"\$d\""
echo "tor-daten/onion key written (owner 10002, mode 400): $(bash "$(dirname "$0")/tor-onion.sh" adresse)"

if [[ "$NEUSTART" == 1 ]]; then
	if "${SSH[@]}" "test -f '$ZIEL/compose.yaml'"; then
		"${SSH[@]}" "cd '$ZIEL' && docker compose up -d --remove-orphans"
		echo "Stack (re)started."
	else
		echo "No compose.yaml in ${ZIEL} yet – the stack starts with the first deploy."
	fi
fi
