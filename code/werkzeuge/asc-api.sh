#!/usr/bin/env bash
# App Store Connect API call from the Werkstatt host (BA-23/T08). ES256 JWT built with openssl from the
# vault entry gemeinsam/app-store-connect; the key only travels through pipes (never a file, never argv).
#   werkzeuge/asc-api.sh GET  /v1/bundleIds?filter[identifier]=de.marlonmagdich.chat
#   werkzeuge/asc-api.sh POST /v1/profiles '<json>'      (body may also come on stdin with '-')
# Prints the JSON response; exit 1 on HTTP >= 400.
set -euo pipefail

methode="$1"; pfad="$2"; body="${3:-}"
[[ "$body" == "-" ]] && body="$(cat)"

b64url() { openssl base64 -A | tr '+/' '-_' | tr -d '='; }
pem_neu() {
	local b64
	b64="$(sed -E 's/-----(BEGIN|END) [A-Z ]+-----//g' | tr -d ' \t\r\n')"
	printf -- '-----BEGIN PRIVATE KEY-----\n%s\n-----END PRIVATE KEY-----\n' "$(fold -w64 <<<"$b64")"
}

kid="$(werkstatt-zugang wert gemeinsam/app-store-connect key_id)"
iss="$(werkstatt-zugang wert gemeinsam/app-store-connect issuer_id)"
jetzt="$(date +%s)"
kopf="$(printf '{"alg":"ES256","kid":"%s","typ":"JWT"}' "$kid" | b64url)"
inhalt="$(printf '{"iss":"%s","iat":%d,"exp":%d,"aud":"appstoreconnect-v1"}' "$iss" "$jetzt" $((jetzt + 600)) | b64url)"
# DER ECDSA signature -> raw r||s (32 bytes each) as JWS requires.
roh="$(printf '%s.%s' "$kopf" "$inhalt" |
	openssl dgst -sha256 -sign <(werkstatt-zugang wert gemeinsam/app-store-connect p8 | pem_neu) |
	openssl asn1parse -inform DER | awk -F: '/INTEGER/ {print $NF}' |
	while read -r h; do printf '%064s' "$(sed -E 's/^(00)+//' <<<"$h")" | tr ' ' 0; done)"
token="$kopf.$inhalt.$(printf '%s' "$roh" | perl -pe 's/([0-9A-Fa-f]{2})/chr hex $1/ge' | b64url)"

args=(-sS -w '\n%{http_code}' -X "$methode" -H "Authorization: Bearer $token" -H 'Content-Type: application/json')
[[ -n "$body" ]] && args+=(--data-binary @-)
antwort="$(printf '%s' "$body" | curl "${args[@]}" "https://api.appstoreconnect.apple.com$pfad")"
code="${antwort##*$'\n'}"
printf '%s\n' "${antwort%$'\n'*}"
[[ "$code" -lt 400 ]]
