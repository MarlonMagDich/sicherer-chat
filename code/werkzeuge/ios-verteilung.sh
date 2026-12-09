#!/usr/bin/env bash
# One-time (and yearly renewal) setup of manual App Store signing for CI (BA-23/T08). Creates an
# Apple Distribution certificate (fresh RSA key, CSR) and an IOS_APP_STORE profile for
# de.marlonmagdich.chat through the App Store Connect API (werkzeuge/asc-api.sh) and stores them in the
# vault; key material only travels through pipes and process substitution, never a file or argv.
#   ios-verteilung        passwort = p12 password (generated)
#   ios-verteilung-p12    passwort = base64 p12 (certificate + key; 3DES/SHA1 so macOS `security` imports it)
# The profile stays at Apple (too large for a vault field, not secret); CI fetches it by name (sigh).
# Then run werkzeuge/github-secrets.sh. Renewal: revoke the old certificate, delete the two entries
# on the web page, delete the profile at Apple, run this again.
set -euo pipefail
cd "$(dirname "$0")"

BUNDLE=de.marlonmagdich.chat
PROFIL_NAME="Sicherer Chat App Store"

vorhanden="$(werkstatt-zugang liste 2>/dev/null)"
for e in ios-verteilung ios-verteilung-p12; do
	if grep -qE "(^|/)$e " <<<"$vorhanden"; then echo "vault entry $e exists – abort" >&2; exit 1; fi
done

bundle_id="$(./asc-api.sh GET "/v1/bundleIds?filter%5Bidentifier%5D=$BUNDLE" | jq -er '.data[0].id')"

werkstatt-zugang anlegen ios-verteilung --beschreibung "iOS CI (BA-23/T08): Passwort der Verteilungs-p12" --passwort-erzeugen
P12_PASSWORT="$(werkstatt-zugang wert ios-verteilung passwort)"
export P12_PASSWORT

schluessel="$(openssl genrsa 2048 2>/dev/null)"
csr="$(openssl req -new -key <(printf '%s\n' "$schluessel") -subj "/CN=Sicherer Chat CI")"
antwort="$(jq -n --arg csr "$csr" \
	'{data:{type:"certificates",attributes:{certificateType:"DISTRIBUTION",csrContent:$csr}}}' |
	./asc-api.sh POST /v1/certificates -)"
cert_id="$(jq -er '.data.id' <<<"$antwort")"
cert_pem="$(jq -er '.data.attributes.certificateContent' <<<"$antwort" | openssl base64 -d -A | openssl x509 -inform DER)"
echo "certificate $cert_id ($(openssl x509 -noout -subject -enddate <<<"$cert_pem" | tr '\n' ' '))"

openssl pkcs12 -export -inkey <(printf '%s\n' "$schluessel") -in <(printf '%s\n' "$cert_pem") \
	-name "Sicherer Chat CI" -passout env:P12_PASSWORT \
	-certpbe PBE-SHA1-3DES -keypbe PBE-SHA1-3DES -macalg sha1 |
	openssl base64 -A |
	werkstatt-zugang anlegen ios-verteilung-p12 --beschreibung "iOS CI (BA-23/T08): Apple-Distribution-Zertifikat $cert_id als p12 (base64)" --passwort-stdin
unset schluessel P12_PASSWORT

jq -n --arg n "$PROFIL_NAME" --arg b "$bundle_id" --arg c "$cert_id" \
	'{data:{type:"profiles",attributes:{name:$n,profileType:"IOS_APP_STORE"},
	  relationships:{bundleId:{data:{type:"bundleIds",id:$b}},certificates:{data:[{type:"certificates",id:$c}]}}}}' |
	./asc-api.sh POST /v1/profiles - | jq -er '.data.attributes.uuid' | sed 's/^/profile /'
echo "next: werkzeuge/github-secrets.sh"
