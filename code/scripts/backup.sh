#!/usr/bin/env bash
# Dump of the directory DB on LXC 114 right before a rollout, for the rollback only (BA-43);
# run by install-backup.sh. Real backups run centrally through PBS.
# `sqlite3 .backup` is consistent while the server runs (WAL). Only daten/chat.db: blobs in
# daten/dateien are ciphertext that expires after at most 4 days and are not dumped.
# The DB holds no plaintext and no IPs (D-06/R-10); the dump stays root-only on the LXC. Only the latest
# one is kept; tmpfiles.d/sicherer-chat.conf deletes it after 6 days (privacy page: 7 days).
set -euo pipefail
umask 077
DB="${CHAT_DB:-/opt/sicherer-chat/daten/chat.db}"
ZIEL="${CHAT_BACKUP_DIR:-/var/backups/sicherer-chat}"
[[ -f "$DB" ]] || { echo "Database missing: $DB" >&2; exit 1; }
install -d -m 700 "$ZIEL"
datei="$ZIEL/chat-$(date +%Y%m%d-%H%M%S).db"
sqlite3 "$DB" ".timeout 10000" ".backup '$datei.neu'"
ok="$(sqlite3 "$datei.neu" 'PRAGMA integrity_check;')"
[[ "$ok" == "ok" ]] || { rm -f "$datei.neu"; echo "Integrity check failed: $ok" >&2; exit 1; }
mv -f "$datei.neu" "$datei"
echo "Dump written: $datei ($(stat -c %s "$datei") bytes)"
# Everything older goes, including -wal/-shm files and aborted `.neu` dumps.
find "$ZIEL" -maxdepth 1 -type f -name 'chat*.db*' ! -name "${datei##*/}" -delete
