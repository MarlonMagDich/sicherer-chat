#!/usr/bin/env bash
# Cloudflare tunnel for Sicherer Chat (BA-11 T03). Runs on the Werkstatt host.
# Idempotent; never prints secret values. Touches only its own tunnel, record and page rules.
#   - remotely managed tunnel "$TUNNEL_NAME"; ingress $CF_HOSTNAME -> http://server:8080, rest -> 404
#   - proxied CNAME chat -> <tunnel-id>.cfargotunnel.com (no other record)
#   - WebSockets on (zone setting; only switched on if off)
#   - page rules for $CF_HOSTNAME only: /api* cache bypass; Rocket Loader and e-mail obfuscation off
#     (the API token may not edit Cache/Configuration Rules; page rules are allowed). Analytics
#     (RUM) injection cannot be switched per host with this token: the server sends
#     `Cache-Control: no-transform` everywhere and `--pruefen` checks the served files byte for byte.
#   - tunnel token -> access entry cloudflare-tunnel (secret field passwort), only if missing
#
# Usage: cloudflare/tunnel.sh [--liste | --pruefen | --entfernen]
#   --liste      the zone's record list (type name, no content) – for before/after diffs
#   --pruefen    public check: every file of the signed manifest is served unchanged, /api not cached
#   --entfernen  delete page rules, CNAME (only if it points to this tunnel) and tunnel (rollback)
set -euo pipefail
umask 077

CF_API="https://api.cloudflare.com/client/v4"
CF_ZONE_NAME="marlonmagdich.de"
CF_HOSTNAME="chat.marlonmagdich.de"
# FE-15: second host for the iPhone's „In der App öffnen“ (server: UEBERGABE_HOST), no page rules needed
CF_UEBERGABE="chat-app.marlonmagdich.de"
CF_ZUGANG="gemeinsam/cloudflare-api"
TUNNEL_NAME="sicherer-chat"
ZUGANG_TUNNEL="cloudflare-tunnel"
SERVICE="http://server:8080"

for cmd in werkstatt-zugang curl jq openssl sha256sum; do
	command -v "$cmd" >/dev/null || { echo "Missing: $cmd" >&2; exit 1; }
done

if [[ "${1:-}" == "--pruefen" ]]; then
	basis="https://$CF_HOSTNAME"
	sig="$(curl -sSf --max-time 20 "$basis/manifest.sig.json")"
	fehler=0
	while IFS=$'\t' read -r pfad soll; do
		ist="$(curl -sSf --max-time 30 -H 'Accept-Encoding: identity' "$basis$pfad" | sha256sum | cut -d' ' -f1)"
		if [[ "$ist" != "$soll" ]]; then echo "CHANGED in transit: $pfad" >&2; fehler=1; fi
	done < <(jq -r '.manifest | fromjson | .dateien | to_entries[] | "\(.key)\t\(.value)"' <<<"$sig")
	echo "$(jq -r '.manifest | fromjson | .dateien | length' <<<"$sig") files compared"
	for i in 1 2; do
		cs="$(curl -sS -o /dev/null -D - --max-time 20 "$basis/api/gesundheit" | tr -d '\r' | awk -F': ' 'tolower($1)=="cf-cache-status"{print $2}')"
		case "${cs:-NONE}" in HIT | STALE | UPDATING | REVALIDATED) echo "/api cached ($cs)" >&2; fehler=1 ;; esac
	done
	echo "/api/gesundheit cf-cache-status: ${cs:-none}"
	[[ $fehler == 0 ]] && echo "pruefen ok" || exit 1
	exit 0
fi

# cf METHOD PATH [JSON-BODY] – prints the response JSON; fails on success != true.
# The token goes to curl via a process substitution, never on a command line.
cf() {
	local method="$1" path="$2" body="${3:-}" out
	local args=(-sS --max-time 30 -X "$method" -H "Content-Type: application/json")
	[[ -n "$body" ]] && args+=(--data-binary @-)
	out="$(curl "${args[@]}" --header @<(printf 'Authorization: Bearer %s\n' "$CF_TOKEN") \
		"$CF_API$path" <<<"$body")"
	if [[ "$(jq -r '.success' <<<"$out" 2>/dev/null)" != "true" ]]; then
		echo "Cloudflare API $method $path failed: $(jq -c '.errors' <<<"$out" 2>/dev/null || echo 'no JSON')" >&2
		return 1
	fi
	printf '%s\n' "$out"
}

CF_TOKEN="$(werkstatt-zugang wert "$CF_ZUGANG" passwort)"
CF_ACCOUNT="$(werkstatt-zugang wert "$CF_ZUGANG" konto_id)"
CF_ZONE="$(cf GET "/zones?name=$CF_ZONE_NAME" | jq -r '.result[0].id // empty')"
[[ -n "$CF_ZONE" ]] || { echo "Zone $CF_ZONE_NAME not found for this token" >&2; exit 1; }

tunnel_id() {
	cf GET "/accounts/$CF_ACCOUNT/cfd_tunnel?is_deleted=false&name=$TUNNEL_NAME" | jq -r '.result[0].id // empty'
}

# Page rules of this host: "<id>\t<url pattern>"
eigene_regeln() {
	cf GET "/zones/$CF_ZONE/pagerules" |
		jq -r --arg h "$CF_HOSTNAME/" '.result[] | select(.targets[0].constraint.value | startswith($h)) | "\(.id)\t\(.targets[0].constraint.value)"'
}

case "${1:-}" in
--liste)
	cf GET "/zones/$CF_ZONE/dns_records?per_page=500" | jq -r '.result[] | "\(.type) \(.name)"' | sort
	cf GET "/zones/$CF_ZONE/pagerules" | jq -r '.result[] | "pagerule \(.targets[0].constraint.value) \([.actions[] | "\(.id)=\(.value)"] | join(","))"'
	exit 0
	;;
--entfernen)
	while IFS=$'\t' read -r id muster; do
		[[ -n "$id" ]] || continue
		cf DELETE "/zones/$CF_ZONE/pagerules/$id" >/dev/null
		echo "Page rule deleted: $muster"
	done < <(eigene_regeln)
	tid="$(tunnel_id)"
	for host in "$CF_HOSTNAME" "$CF_UEBERGABE"; do
		rec="$(cf GET "/zones/$CF_ZONE/dns_records?name=$host" | jq -c '.result[0] // empty')"
		if [[ -n "$rec" && -n "$tid" && "$(jq -r '.content' <<<"$rec")" == "$tid.cfargotunnel.com" ]]; then
			cf DELETE "/zones/$CF_ZONE/dns_records/$(jq -r '.id' <<<"$rec")" >/dev/null
			echo "DNS deleted: $host"
		elif [[ -n "$rec" ]]; then
			echo "DNS $host does not point to tunnel $TUNNEL_NAME – left untouched" >&2
		fi
	done
	if [[ -n "$tid" ]]; then
		cf DELETE "/accounts/$CF_ACCOUNT/cfd_tunnel/$tid/connections" >/dev/null || true
		cf DELETE "/accounts/$CF_ACCOUNT/cfd_tunnel/$tid" >/dev/null
		echo "Tunnel deleted: $TUNNEL_NAME ($tid). Access entry $ZUGANG_TUNNEL is stale now."
	fi
	exit 0
	;;
"") ;;
-h | --hilfe | --help) sed -n '2,18p' "$0"; exit 0 ;;
*) echo "Unknown option: $1" >&2; exit 2 ;;
esac

tid="$(tunnel_id)"
if [[ -z "$tid" ]]; then
	# secret via stdin, never on a command line (PD3-05)
	body="$(openssl rand -base64 32 | jq -Rn --arg n "$TUNNEL_NAME" \
		'{name: $n, config_src: "cloudflare", tunnel_secret: input}')"
	tid="$(cf POST "/accounts/$CF_ACCOUNT/cfd_tunnel" "$body" | jq -r '.result.id')"
	unset body
	echo "Tunnel created: $TUNNEL_NAME ($tid)"
else
	echo "Tunnel exists: $TUNNEL_NAME ($tid)"
fi

# WebSockets need no extra origin setting in cloudflared; noTLSVerify is irrelevant (plain HTTP
# on the compose network). Long-lived WebSocket connections are kept by cloudflared itself.
config="$(jq -n --arg h "$CF_HOSTNAME" --arg u "$CF_UEBERGABE" --arg s "$SERVICE" '{config: {ingress: [
	{hostname: $h, service: $s, originRequest: {}},
	{hostname: $u, service: $s, originRequest: {}},
	{service: "http_status:404"}]}}')"
cf PUT "/accounts/$CF_ACCOUNT/cfd_tunnel/$tid/configurations" "$config" >/dev/null
echo "Ingress set: $CF_HOSTNAME, $CF_UEBERGABE -> $SERVICE, catch-all 404"

if werkstatt-zugang wert "$ZUGANG_TUNNEL" passwort >/dev/null 2>&1; then
	echo "Access entry $ZUGANG_TUNNEL exists (unchanged)"
else
	cf GET "/accounts/$CF_ACCOUNT/cfd_tunnel/$tid/token" | jq -j '.result' |
		werkstatt-zugang anlegen "$ZUGANG_TUNNEL" --passwort-stdin \
			--beschreibung "Cloudflare tunnel token ($TUNNEL_NAME) for cloudflared on LXC 114; written to tunnel.token by setup-env.sh" \
			--feld "tunnel_id=$tid" --feld "tunnel_name=$TUNNEL_NAME"
	echo "Access entry $ZUGANG_TUNNEL created"
fi

target="$tid.cfargotunnel.com"
for host in "$CF_HOSTNAME" "$CF_UEBERGABE"; do
	rec="$(cf GET "/zones/$CF_ZONE/dns_records?name=$host" | jq -c '.result[0] // empty')"
	dns="$(jq -n --arg n "$host" --arg c "$target" \
		'{type: "CNAME", name: $n, content: $c, proxied: true, ttl: 1, comment: "sicherer-chat BA-11 tunnel"}')"
	if [[ -z "$rec" ]]; then
		cf POST "/zones/$CF_ZONE/dns_records" "$dns" >/dev/null
		echo "DNS created: $host CNAME $target (proxied)"
	elif [[ "$(jq -r '.type' <<<"$rec")" == "CNAME" && "$(jq -r '.content' <<<"$rec")" == "$target" ]]; then
		echo "DNS exists: $host CNAME $target"
	else
		echo "DNS $host exists with other content – not overwritten" >&2
		exit 1
	fi
done

if [[ "$(cf GET "/zones/$CF_ZONE/settings/websockets" | jq -r '.result.value')" != "on" ]]; then
	cf PATCH "/zones/$CF_ZONE/settings/websockets" '{"value":"on"}' >/dev/null
	echo "WebSockets switched on (zone)"
else
	echo "WebSockets on (zone, unchanged)"
fi

# regel <pattern> <priority> <actions-json>: create or update the page rule for exactly this pattern.
regel() {
	local muster="$1" prio="$2" aktionen="$3" id body
	id="$(eigene_regeln | awk -F'\t' -v m="$muster" '$2==m{print $1; exit}')"
	body="$(jq -n --arg m "$muster" --argjson p "$prio" --argjson a "$aktionen" \
		'{targets: [{target: "url", constraint: {operator: "matches", value: $m}}], actions: $a, priority: $p, status: "active"}')"
	if [[ -z "$id" ]]; then
		cf POST "/zones/$CF_ZONE/pagerules" "$body" >/dev/null
		echo "Page rule created: $muster"
	else
		cf PUT "/zones/$CF_ZONE/pagerules/$id" "$body" >/dev/null
		echo "Page rule updated: $muster"
	fi
}
aus='[{"id":"rocket_loader","value":"off"},{"id":"email_obfuscation","value":"off"},{"id":"server_side_exclude","value":"off"}]'
# Only one page rule applies per request (highest priority): /api* repeats the "off" actions.
regel "$CF_HOSTNAME/*" 1 "$aus"
regel "$CF_HOSTNAME/api*" 2 "$(jq -c '. + [{"id":"cache_level","value":"bypass"}]' <<<"$aus")"
