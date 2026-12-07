#!/usr/bin/env bash
# Daily backup of the directory DB on LXC 114 (BA-11 T06), run by sicherer-chat-backup.timer.
# `sqlite3 .backup` is consistent while the server runs (WAL). Only daten/chat.db: blobs in
# daten/dateien are ciphertext that expires after at most 4 days and are not backed up.
# The DB holds no plaintext and no IPs (D-06/R-10); backups stay root-only on the LXC.
set -euo pipefail
umask 077
DB="${CHAT_DB:-/opt/sicherer-chat/daten/chat.db}"
ZIEL="${CHAT_BACKUP_DIR:-/var/backups/sicherer-chat}"
BEHALTEN="${CHAT_BACKUP_BEHALTEN:-14}"
[[ -f "$DB" ]] || { echo "Database missing: $DB" >&2; exit 1; }
install -d -m 700 "$ZIEL"
datei="$ZIEL/chat-$(date +%Y%m%d-%H%M%S).db"
sqlite3 "$DB" ".timeout 10000" ".backup '$datei.neu'"
ok="$(sqlite3 "$datei.neu" 'PRAGMA integrity_check;')"
[[ "$ok" == "ok" ]] || { rm -f "$datei.neu"; echo "Integrity check failed: $ok" >&2; exit 1; }
mv -f "$datei.neu" "$datei"
echo "Backup written: $datei ($(stat -c %s "$datei") bytes)"
mapfile -t alt < <(ls -1t "$ZIEL"/chat-*.db 2>/dev/null | tail -n +"$((BEHALTEN + 1))")
if ((${#alt[@]})); then rm -f -- "${alt[@]}"; echo "Removed ${#alt[@]} old backup(s)."; fi
