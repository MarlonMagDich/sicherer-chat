#!/usr/bin/env bash
# CSP and code-integrity checks (BA-10 T07, R-14). Run from anywhere after `npm run build` and
# `cargo build -p server`: security headers of the real server, no inline script/style and no
# eval in web/dist, the service worker uses the server's CSP for cached files.
set -uo pipefail
cd "$(dirname "$0")/.."

dist=web/dist
fehler=0
nein() { echo "FEHLER: $*"; fehler=1; }

[ -f "$dist/index.html" ] && [ -f "$dist/sw.js" ] || { echo "FEHLER: $dist not built"; exit 1; }

# --- dist content -------------------------------------------------------------------------
html="$(find "$dist" -name '*.html')"
grep -Eq '<script(>| [^>]*>[^<])' $html && nein "inline <script> in HTML"
grep -Eqi '<script[^>]+src="(https?:)?//' $html && nein "third-party script in HTML"
grep -Eqi '<link[^>]+href="(https?:)?//' $html && nein "third-party stylesheet/link in HTML"
grep -Eqi '<style' $html && nein "inline <style> in HTML"
grep -Eqi ' style=' $html && nein "style attribute in HTML"
grep -Eqi ' on[a-z]+=' $html && nein "inline event handler in HTML"
grep -rEqi 'url\(data:|src="data:' "$dist" --include='*.html' --include='*.css' && nein "data: URI"
# eval and its relatives (the wasm glue must not need them either).
grep -lE '(^|[^.A-Za-z0-9_$])eval\(|new Function\(|setTimeout\("|setInterval\("' \
  $(find "$dist" -name '*.js') >/dev/null && nein "eval/new Function in dist JS: $(grep -lE '(^|[^.A-Za-z0-9_$])eval\(|new Function\(' $(find "$dist" -name '*.js') | tr '\n' ' ')"
# Svelte sources: no style attributes/directives (would become inline styles at runtime).
grep -rEn ' style=|style:[a-z-]+=' web/src --include='*.svelte' && nein "style attribute in Svelte source"

# --- headers of the real server -----------------------------------------------------------
server=target/debug/server
[ -x "$server" ] || { echo "FEHLER: $server missing (cargo build -p server)"; exit 1; }
daten="$(mktemp -d)"
port=$(( 20000 + RANDOM % 20000 ))
CHAT_ADRESSE="127.0.0.1:$port" CHAT_DATEN="$daten" CHAT_WEB="$dist" CHAT_REGISTRIERUNG=offen \
  "$server" >"$daten/server.log" 2>&1 &
pid=$!
trap 'kill $pid 2>/dev/null; rm -rf "$daten"' EXIT
for _ in $(seq 50); do curl -s -o /dev/null "http://127.0.0.1:$port/" && break; sleep 0.1; done

kopf() { curl -s -D - -o /dev/null "http://127.0.0.1:$port$1" | tr -d '\r'; }
wert() { grep -i "^$2:" <<<"$1" | head -1 | cut -d' ' -f2-; }

csp_soll="default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; connect-src 'self'; img-src 'self' blob:; object-src 'none'; base-uri 'none'; frame-ancestors 'none'"
asset="/assets/$(basename "$(ls "$dist"/assets/index.*.js | head -1)")"
for pfad in / /index.html /sw.js "$asset" /beliebiger/pfad /api/push; do
  k="$(kopf "$pfad")"
  csp="$(wert "$k" content-security-policy)"
  [ "$csp" = "$csp_soll" ] || nein "$pfad: CSP '$csp'"
  grep -Eq "unsafe-inline|'unsafe-eval'|https?:|\*" <<<"$csp" && nein "$pfad: CSP too loose"
  [ "$(wert "$k" strict-transport-security)" = "max-age=63072000; includeSubDomains" ] || nein "$pfad: HSTS"
  [ "$(wert "$k" x-content-type-options)" = "nosniff" ] || nein "$pfad: nosniff"
  [ "$(wert "$k" referrer-policy)" = "no-referrer" ] || nein "$pfad: referrer-policy"
  [ "$(wert "$k" cross-origin-opener-policy)" = "same-origin" ] || nein "$pfad: COOP"
  case "$pfad" in
    /assets/*) [ "$(wert "$k" cache-control)" = "public, max-age=31536000, immutable, no-transform" ] || nein "$pfad: cache" ;;
    /api/*) [ "$(wert "$k" cache-control)" = "no-store, no-transform" ] || nein "$pfad: cache '$(wert "$k" cache-control)'" ;;
    *) [ "$(wert "$k" cache-control)" = "no-cache, no-transform" ] || nein "$pfad: cache '$(wert "$k" cache-control)'" ;;
  esac
done
[ -n "$(wert "$(kopf /)" permissions-policy)" ] || nein "/: permissions-policy"
# Files the service worker caches get the same security headers (sw/versionen.ts KOPFZEILEN),
# not whatever the server sends: every header value the server sets must be in sw.js (PC-07).
grep -qF "$csp_soll" "$dist/sw.js" || nein "sw.js does not carry the server CSP"
k="$(kopf /)"
for name in strict-transport-security referrer-policy permissions-policy x-content-type-options cross-origin-opener-policy; do
  soll="$(wert "$k" "$name")"
  [ -n "$soll" ] && grep -qF -- "$soll" "$dist/sw.js" || nein "sw.js does not carry the server header $name ('$soll')"
done

[ "$fehler" = 0 ] && echo "csp ok"
exit "$fehler"
