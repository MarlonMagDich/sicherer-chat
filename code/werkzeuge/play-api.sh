#!/usr/bin/env bash
# Google Play Developer API call from the Werkstatt host (BA-25/T09). RS256 JWT built with openssl from
# the vault entry play-dienstkonto-datei; key and token only travel through pipes (never a file, never argv).
#   werkzeuge/play-api.sh POST /edits '{}'                     (path below /applications/de.marlonmagdich.chat)
#   werkzeuge/play-api.sh GET  /edits/<id>/tracks/alpha
#   werkzeuge/play-api.sh PUT  /edits/<id>/testers/alpha '<json>'
#   werkzeuge/play-api.sh POST /edits/<id>:commit              (DELETE /edits/<id> discards the edit)
#   werkzeuge/play-api.sh BILD /edits/<id>/listings/de-DE/icon datei.png   (media upload: icon, featureGraphic, phoneScreenshots)
# Prints the JSON response; exit 1 on HTTP >= 400.
set -euo pipefail

methode="$1"; pfad="$2"; body="${3:-}"
paket="de.marlonmagdich.chat"

konto() { werkstatt-zugang wert play-dienstkonto-datei json; }
feld() { konto | python3 -I -c 'import json,sys; sys.stdout.write(json.load(sys.stdin)[sys.argv[1]])' "$1"; }
b64url() { openssl base64 -A | tr '+/' '-_' | tr -d '='; }

jetzt="$(date +%s)"
kopf="$(printf '{"alg":"RS256","typ":"JWT"}' | b64url)"
inhalt="$(printf '{"iss":"%s","scope":"https://www.googleapis.com/auth/androidpublisher","aud":"https://oauth2.googleapis.com/token","iat":%d,"exp":%d}' \
	"$(feld client_email)" "$jetzt" $((jetzt + 600)) | b64url)"
signatur="$(printf '%s.%s' "$kopf" "$inhalt" | openssl dgst -sha256 -sign <(feld private_key) | b64url)"
token="$(printf 'grant_type=urn%%3Aietf%%3Aparams%%3Aoauth%%3Agrant-type%%3Ajwt-bearer&assertion=%s.%s.%s' "$kopf" "$inhalt" "$signatur" |
	curl -sS --data-binary @- https://oauth2.googleapis.com/token |
	python3 -I -c 'import json,sys
d=json.load(sys.stdin)
if "access_token" not in d: sys.exit("token: %s %s" % (d.get("error"), d.get("error_description")))
sys.stdout.write(d["access_token"])')"

if [[ "$methode" == BILD ]]; then
	antwort="$(curl -sS -w '\n%{http_code}' -H @<(printf 'Authorization: Bearer %s\n' "$token") -H 'Content-Type: image/png' \
		--data-binary "@$body" "https://androidpublisher.googleapis.com/upload/androidpublisher/v3/applications/$paket$pfad?uploadType=media")"
	code="${antwort##*$'\n'}"
	printf '%s\n' "${antwort%$'\n'*}"
	[[ "$code" -lt 400 ]]
	exit
fi

args=(-sS -w '\n%{http_code}' -X "$methode" -H 'Content-Type: application/json')
antwort="$(printf '%s' "$body" | curl "${args[@]}" -H @<(printf 'Authorization: Bearer %s\n' "$token") --data-binary @- \
	"https://androidpublisher.googleapis.com/androidpublisher/v3/applications/$paket$pfad")"
code="${antwort##*$'\n'}"
printf '%s\n' "${antwort%$'\n'*}"
[[ "$code" -lt 400 ]]
