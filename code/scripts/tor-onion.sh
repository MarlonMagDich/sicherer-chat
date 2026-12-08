#!/usr/bin/env bash
# Onion service v3 key of the server (BA-20, D-26), derived from the vault entry tor-onion/passwort
# (generated, never shown). Runs on the Werkstatt host. Never prints secret values.
#
# Usage: scripts/tor-onion.sh adresse      prints the public onion address (<56 chars>.onion)
#        scripts/tor-onion.sh schluessel   writes Tor's hs_ed25519_secret_key file to stdout
#                                          (pipe only; refused on a terminal)
#
# Derivation: seed = SHA-256("sicherer-chat/tor-onion/v1" || 0x00 || passwort); the ed25519 key of
# that seed (RFC 8032) is the service key. Tor stores it expanded: SHA-512(seed) with the scalar
# clamped, behind a 32-byte header. The address is base32(pub || checksum || 0x03), checksum =
# SHA3-256(".onion checksum" || pub || 0x03)[:2] (rend-spec-v3).
set -euo pipefail
umask 077

modus="${1:-}"
case "$modus" in
adresse | schluessel) ;;
-h | --hilfe | --help) sed -n '2,12p' "$0"; exit 0 ;;
*) echo "Usage: $0 adresse|schluessel" >&2; exit 2 ;;
esac
if [[ "$modus" == schluessel && -t 1 ]]; then
	echo "Refusing to write the secret key to a terminal." >&2
	exit 1
fi

# The value reaches python only through a pipe (never argv/env); python derives everything.
werkstatt-zugang wert tor-onion passwort | python3 -I -c '
import base64, hashlib, subprocess, sys
modus = sys.argv[1]
wert = sys.stdin.buffer.read().rstrip(b"\n")
if len(wert) < 32:
    sys.exit("tor-onion/passwort missing or too short")
seed = hashlib.sha256(b"sicherer-chat/tor-onion/v1\x00" + wert).digest()
if modus == "schluessel":
    h = bytearray(hashlib.sha512(seed).digest())
    h[0] &= 248
    h[31] &= 127
    h[31] |= 64
    sys.stdout.buffer.write(b"== ed25519v1-secret: type0 ==\x00\x00\x00" + bytes(h))
    sys.exit(0)
# PKCS#8 DER of a raw ed25519 seed; openssl prints the SubjectPublicKeyInfo (last 32 bytes).
der = bytes.fromhex("302e020100300506032b657004220420") + seed
spki = subprocess.run(["openssl", "pkey", "-inform", "DER", "-pubout", "-outform", "DER"],
                      input=der, capture_output=True, check=True).stdout
pub = spki[-32:]
pruef = hashlib.sha3_256(b".onion checksum" + pub + b"\x03").digest()[:2]
print(base64.b32encode(pub + pruef + b"\x03").decode().lower() + ".onion")
' "$modus"
