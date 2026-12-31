#!/usr/bin/env bash
# Read-only check after a rollout (BA-43): old backup timer gone, age limit installed, exactly one
# finished and readable dump, server healthy. Exit 0 = all ok.
#   scripts/dump-pruefen.sh           from the Werkstatt, runs itself on the LXC over SSH
#   scripts/dump-pruefen.sh --lokal   on the machine itself
# shellcheck disable=SC2317 # the checks are called by name
set -euo pipefail
if [[ "${1:-}" != "--lokal" ]]; then
	HOST="$(werkstatt-zugang wert ssh-deploy host)"
	eval "$(ssh-agent -s)" >/dev/null
	trap 'ssh-agent -k >/dev/null' EXIT
	ssh-add -q - <<<"$(werkstatt-zugang wert ssh-deploy schluessel)" 2>/dev/null
	ssh -o BatchMode=yes "root@$HOST" bash -s -- --lokal <"$0"
	exit
fi
ZIEL="${CHAT_BACKUP_DIR:-/var/backups/sicherer-chat}"
REGEL="${CHAT_TMPFILES:-/etc/tmpfiles.d/sicherer-chat.conf}"
BASIS="${CHAT_BASIS:-/opt/sicherer-chat}"
rc=0
pruefe() { if "$2"; then echo "ok    $1"; else echo "FAIL  $1"; rc=1; fi; }
# Each check returns non-zero when a command in it fails, not only on a wrong value.
timer_weg() { local e; e="$(systemctl list-unit-files --no-legend --no-pager)" && [[ -n "$e" && "$e" != *sicherer-chat-backup.* ]]; }
regel_da() { grep -qE '^d /var/backups/sicherer-chat .* m:5d$' "$REGEL"; }
aufraeumen_aktiv() {
	local e
	systemctl is-active --quiet systemd-tmpfiles-clean.timer || return 1
	# show also exits 0 for a missing unit, hence LoadState
	e="$(systemctl show -p LoadState -p ActiveState -p Result systemd-tmpfiles-clean.service)" || return 1
	[[ "$e" == *LoadState=loaded* && "$e" == *Result=success* && "$e" == *ActiveState=* && "$e" != *ActiveState=failed* ]]
}
ein_dump() {
	local e ok
	e="$(find "$ZIEL" -mindepth 1)" || return 1
	[[ -f "$e" && "${e##*/}" == chat-*.db ]] || return 1 # several files are no single path
	# immutable: no -wal/-shm files are created next to the dump
	ok="$(sqlite3 "file:$e?immutable=1" 'PRAGMA integrity_check; SELECT COUNT(*) > 0 FROM sqlite_master;')" || return 1
	[[ "$ok" == $'ok\n1' ]]
}
nicht_zu_alt() { local e; e="$(find "$ZIEL" -type f -mmin +10080)" && [[ -z "$e" ]]; }
gesund() { local e; e="$(cd "$BASIS" && docker compose ps --format '{{.Health}}' server </dev/null)" && [[ "$e" == healthy ]]; }
pruefe "backup timer and service gone" timer_weg
pruefe "age limit installed" regel_da
pruefe "daily cleanup active, last run not failed" aufraeumen_aktiv
pruefe "exactly one finished, readable dump" ein_dump
pruefe "no dump older than 7 days" nicht_zu_alt
pruefe "server healthy" gesund
exit "$rc"
