#!/usr/bin/env bash
# App Review test contact on LXC 114 (BA-23/T07, D-30). Runs on the Werkstatt host; never prints
# secret values. The bot (crates/klient/examples/pruefkontakt.rs) runs as systemd unit
# `sicherer-chat-pruefkontakt` (DynamicUser, state in /var/lib/sicherer-chat-pruefkontakt) against
# the local server http://127.0.0.1:8080.
#
# Usage: scripts/pruefkontakt.sh start|stopp|status
#   start   build the bot, copy it, render the passphrase (vault entry `pruefkontakt`) into
#           /etc/sicherer-chat-pruefkontakt.env (root, 600); on the first start mint the special
#           invite (`server einladung pruefkontakt`) so the account `pruefkontakt` registers once
#   stopp   stop and disable the unit after App Review (account and store stay for the next review)
#   status  unit state and the last log lines (the bot never logs content)
set -euo pipefail
umask 077
cd "$(dirname "$0")/.."

befehl="${1:-}"
HOST="$(werkstatt-zugang wert ssh-deploy host)"
eval "$(ssh-agent -s)" >/dev/null
trap 'ssh-agent -k >/dev/null 2>&1 || true' EXIT
# The vault value may come as one line: rebuild the PEM layout for ssh-add.
werkstatt-zugang wert ssh-deploy schluessel | python3 -c '
import re, sys
t = sys.stdin.read().replace("\\n", "\n")
m = re.match(r"\s*(-----BEGIN [^-]+-----)(.*?)(-----END [^-]+-----)", t, re.S)
b = re.sub(r"\s+", "", m.group(2))
print(m.group(1)); [print(b[i:i + 70]) for i in range(0, len(b), 70)]; print(m.group(3))' |
	ssh-add -q - 2>/dev/null
lxc() { ssh -o BatchMode=yes "root@${HOST}" "$@"; }

case "$befehl" in
start)
	# shellcheck disable=SC1091
	[ -f "$HOME/.cargo/env" ] && . "$HOME/.cargo/env"
	cargo build -q -p klient --example pruefkontakt --release --locked
	lxc 'install -d -m 755 /opt/sicherer-chat-pruefkontakt'
	# A running bot keeps its binary busy (scp: dest open … Failure).
	lxc 'systemctl stop sicherer-chat-pruefkontakt 2>/dev/null || true'
	scp -q -o BatchMode=yes target/release/examples/pruefkontakt \
		"root@${HOST}:/opt/sicherer-chat-pruefkontakt/pruefkontakt"
	# umask 077 makes the built binary 700; the unit runs as a DynamicUser.
	lxc 'chmod 755 /opt/sicherer-chat-pruefkontakt/pruefkontakt'
	if lxc 'test -f /var/lib/sicherer-chat-pruefkontakt/konto/tresor.db'; then
		einladung=""
	else
		einladung="$(lxc 'cd /opt/sicherer-chat && docker compose exec -T server /app/server einladung pruefkontakt' |
			grep -oE '[0-9a-z]{4}(-[0-9a-z]{4}){7}' | tail -n 1)"
		[ -n "$einladung" ] || { echo "Einladung pruefkontakt konnte nicht erstellt werden" >&2; exit 1; }
	fi
	{
		printf 'PRUEFKONTAKT_SERVER=http://127.0.0.1:8080\n'
		printf 'PRUEFKONTAKT_DATEN=/var/lib/sicherer-chat-pruefkontakt/konto\n'
		printf 'PRUEFKONTAKT_PASSPHRASE=%s\n' "$(werkstatt-zugang wert pruefkontakt passwort)"
		[ -n "$einladung" ] && printf 'PRUEFKONTAKT_EINLADUNG=%s\n' "$einladung"
		true
	} | lxc 'umask 077 && cat > /etc/sicherer-chat-pruefkontakt.env'
	lxc 'cat > /etc/systemd/system/sicherer-chat-pruefkontakt.service' <<'UNIT'
[Unit]
Description=Sicherer Chat – App Review test contact (BA-23, D-30)
After=network-online.target docker.service
Wants=network-online.target

[Service]
EnvironmentFile=/etc/sicherer-chat-pruefkontakt.env
ExecStart=/opt/sicherer-chat-pruefkontakt/pruefkontakt
DynamicUser=yes
StateDirectory=sicherer-chat-pruefkontakt
StateDirectoryMode=0700
Restart=always
RestartSec=10
NoNewPrivileges=yes
ProtectSystem=strict
ProtectHome=yes
PrivateTmp=yes
MemoryMax=256M

[Install]
WantedBy=multi-user.target
UNIT
	lxc 'systemctl daemon-reload && systemctl enable --now sicherer-chat-pruefkontakt && systemctl restart sicherer-chat-pruefkontakt'
	sleep 8
	lxc 'systemctl is-active sicherer-chat-pruefkontakt && journalctl -u sicherer-chat-pruefkontakt -n 3 --no-pager -o cat'
	# The invite is single use: drop it from the env file once the account exists.
	lxc 'test -f /var/lib/sicherer-chat-pruefkontakt/konto/tresor.db && sed -i "/^PRUEFKONTAKT_EINLADUNG=/d" /etc/sicherer-chat-pruefkontakt.env'
	;;
stopp)
	lxc 'systemctl disable --now sicherer-chat-pruefkontakt && systemctl is-active sicherer-chat-pruefkontakt || true'
	;;
status)
	lxc 'systemctl is-active sicherer-chat-pruefkontakt; journalctl -u sicherer-chat-pruefkontakt -n 10 --no-pager -o cat'
	;;
*)
	sed -n '2,13p' "$0"
	exit 2
	;;
esac
