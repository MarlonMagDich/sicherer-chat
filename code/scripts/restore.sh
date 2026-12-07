#!/usr/bin/env bash
# Restores the directory DB from a backup on LXC 114 (BA-11 T06). Stops the server, keeps the
# current DB as chat.db.vor-wiederherstellung-<time>, starts the server and waits for health.
#   scripts/restore.sh /var/backups/sicherer-chat/chat-YYYYMMDD-HHMMSS.db
set -euo pipefail
umask 077
QUELLE="${1:?usage: restore.sh <backup.db>}"
BASIS="${CHAT_BASIS:-/opt/sicherer-chat}"
DATEN="$BASIS/daten"
[[ "$(sqlite3 "$QUELLE" 'PRAGMA integrity_check;')" == "ok" ]] || { echo "Backup damaged: $QUELLE" >&2; exit 1; }
cd "$BASIS"
docker compose stop server
if [[ -f "$DATEN/chat.db" ]]; then
	sqlite3 "$DATEN/chat.db" 'PRAGMA wal_checkpoint(TRUNCATE);' >/dev/null || true
	mv "$DATEN/chat.db" "$DATEN/chat.db.vor-wiederherstellung-$(date +%Y%m%d-%H%M%S)"
fi
rm -f "$DATEN/chat.db-wal" "$DATEN/chat.db-shm"
install -o 10001 -g 10001 -m 600 "$QUELLE" "$DATEN/chat.db"
docker compose up -d server
for _ in $(seq 1 30); do
	[[ "$(docker compose ps --format '{{.Health}}' server)" == "healthy" ]] && { echo "Restored from $QUELLE; server healthy"; exit 0; }
	sleep 2
done
echo "Server not healthy after restore – check: docker compose logs server" >&2
exit 1
