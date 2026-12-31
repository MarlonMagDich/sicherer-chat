#!/usr/bin/env bash
# Restores the directory DB from the dump before a rollout on LXC 114 (BA-11 T06). Stops the server,
# keeps the current DB in the dump directory as chat-vor-wiederherstellung-<time>.db (deleted with the
# dumps by age, BA-43; once the server is healthy it is the only copy left there), starts the server and waits for health.
#   scripts/restore.sh /var/backups/sicherer-chat/chat-YYYYMMDD-HHMMSS.db
set -euo pipefail
umask 077
QUELLE="${1:?usage: restore.sh <backup.db>}"
BASIS="${CHAT_BASIS:-/opt/sicherer-chat}"
DATEN="$BASIS/daten"
ABLAGE="${CHAT_BACKUP_DIR:-/var/backups/sicherer-chat}"
[[ "$(sqlite3 "$QUELLE" 'PRAGMA integrity_check;')" == "ok" ]] || { echo "Backup damaged: $QUELLE" >&2; exit 1; }
QUELLE="$(realpath "$QUELLE")"
alt=""
cd "$BASIS"
docker compose stop server
if [[ -f "$DATEN/chat.db" ]]; then
	sqlite3 "$DATEN/chat.db" 'PRAGMA wal_checkpoint(TRUNCATE);' >/dev/null || true
	install -d -m 700 "$ABLAGE"
	alt="$ABLAGE/chat-vor-wiederherstellung-$(date +%Y%m%d-%H%M%S).db"
	mv "$DATEN/chat.db" "$alt"
	chown root:root "$alt"
	chmod 600 "$alt"
	touch "$alt" # the age limit counts from now
fi
rm -f "$DATEN/chat.db-wal" "$DATEN/chat.db-shm"
install -o 10001 -g 10001 -m 600 "$QUELLE" "$DATEN/chat.db"
docker compose up -d server
for _ in $(seq 1 30); do
	[[ "$(docker compose ps --format '{{.Health}}' server)" == "healthy" ]] && {
		# The source is live again: keep one copy only, the replaced DB (BA-43). Until here both stay.
		if [[ -n "$alt" ]]; then
			find "$ABLAGE" -maxdepth 1 -type f -name 'chat*.db*' ! -name "${alt##*/}" -delete
			echo "Replaced DB kept: $alt"
		fi
		echo "Restored from $QUELLE; server healthy"
		exit 0
	}
	sleep 2
done
echo "Server not healthy after restore – check: docker compose logs server" >&2
exit 1
