#!/usr/bin/env bash
# BA-43: dump, restore and rollout check against a temporary directory with stubbed systemctl/docker.
set -euo pipefail
cd "$(dirname "$0")/../scripts"
T="$(mktemp -d)"
trap 'rm -rf "$T"' EXIT
mkdir -p "$T/bin" "$T/basis/daten" "$T/z"
cat >"$T/bin/systemctl" <<'S'
#!/bin/bash
case "$1" in
list-unit-files) [[ -z "${LISTE_KAPUTT:-}" ]] || exit 1; echo "${UNITS:-ssh.service enabled}" ;;
is-active) exit 0 ;;
show)
	[[ -z "${SHOW_KAPUTT:-}" ]] || exit 1
	printf 'Result=%s\nLoadState=%s\nActiveState=%s\n' "${CLEAN_RESULT:-success}" "${CLEAN_LOAD:-loaded}" "${CLEAN_STATE:-inactive}"
	;;
*) exit 1 ;;
esac
S
cat >"$T/bin/docker" <<'S'
#!/bin/bash
[[ "$2" != ps ]] || echo "${GESUND:-healthy}"
S
# restore.sh sets owners (root only) and waits; neither matters here.
printf '#!/bin/bash\nexit 0\n' | tee "$T/bin/chown" >"$T/bin/sleep"
cat >"$T/bin/install" <<'S'
#!/bin/bash
[[ "$1" == -o ]] && shift 4
exec /usr/bin/install "$@"
S
chmod +x "$T"/bin/*
export PATH="$T/bin:$PATH" CHAT_BACKUP_DIR="$T/z" CHAT_BASIS="$T/basis" CHAT_DB="$T/basis/daten/chat.db"
export CHAT_TMPFILES="$PWD/tmpfiles.d/sicherer-chat.conf"
soll() { # soll <0|1> <name> <command…>
	local erwartet="$1" name="$2" rc=0
	shift 2
	"$@" >"$T/aus" 2>&1 || rc=1
	[[ "$rc" == "$erwartet" ]] || { echo "FAIL $name (rc $rc)"; cat "$T/aus"; exit 1; }
}
p() { bash dump-pruefen.sh --lokal; }
sqlite3 "$CHAT_DB" 'PRAGMA journal_mode=WAL; CREATE TABLE t(v); INSERT INTO t VALUES (1);' >/dev/null
soll 1 "no dump" p
touch "$T/z/chat-alt.db" "$T/z/chat-alt.db.neu"
soll 0 "dump" bash backup.sh
soll 0 "check passes" p
soll 1 "timer left" env UNITS="sicherer-chat-backup.timer enabled" bash dump-pruefen.sh --lokal
soll 1 "systemctl fails" env LISTE_KAPUTT=1 bash dump-pruefen.sh --lokal
soll 1 "cleanup failed" env CLEAN_RESULT=exit-code CLEAN_STATE=failed bash dump-pruefen.sh --lokal
soll 1 "cleanup query fails" env SHOW_KAPUTT=1 bash dump-pruefen.sh --lokal
soll 1 "cleanup unit missing" env CLEAN_LOAD=not-found bash dump-pruefen.sh --lokal
soll 1 "unhealthy" env GESUND=unhealthy bash dump-pruefen.sh --lokal
dump="$(ls "$T"/z/chat-*.db)"
touch "$T/z/chat-2.db"; soll 1 "two files" p; rm "$T/z/chat-2.db"
mv "$dump" "$dump.neu"; soll 1 "unfinished dump" p; mv "$dump.neu" "$dump"
cp "$dump" "$T/gut"; echo kaputt >"$dump"; soll 1 "unreadable dump" p; cp "$T/gut" "$dump"
touch -d '8 days ago' "$dump"; soll 1 "too old" p; touch "$dump"
# Rollback: unhealthy keeps both copies, healthy keeps only the replaced DB.
sqlite3 "$CHAT_DB" 'UPDATE t SET v = 2;'
soll 1 "restore unhealthy" env GESUND=unhealthy bash restore.sh "$dump"
[[ "$(find "$T/z" -type f | wc -l)" == 2 && -f "$dump" ]] || { echo "FAIL both copies must stay"; exit 1; }
rm "$T"/z/chat-vor-*; sqlite3 "$CHAT_DB" 'UPDATE t SET v = 2;'
soll 0 "restore healthy" bash restore.sh "$dump"
soll 0 "check passes after rollback" p
[[ "$(sqlite3 "$CHAT_DB" 'SELECT v FROM t')" == 1 ]] || { echo "FAIL dump not live"; exit 1; }
[[ "$(sqlite3 "$(ls "$T"/z/chat-vor-*.db)" 'SELECT v FROM t')" == 2 ]] || { echo "FAIL replaced DB lost"; exit 1; }
# Real expiry: the shipped rule with only path and owner replaced, cleaned by the real systemd-tmpfiles.
mkdir -m 700 "$T/ablauf"
sed "s|/var/backups/sicherer-chat 0700 root root|$T/ablauf 0700 $(id -un) $(id -gn)|" "$CHAT_TMPFILES" >"$T/regel.conf"
grep -q "^d $T/ablauf .* m:5d$" "$T/regel.conf" || { echo "FAIL rule not redirected"; exit 1; }
touch -d '121 hours ago' "$T/ablauf/chat-alt.db"
touch -d '119 hours ago' "$T/ablauf/chat-jung.db"
soll 0 "tmpfiles clean" systemd-tmpfiles --clean "$T/regel.conf"
[[ "$(ls "$T/ablauf")" == chat-jung.db ]] || { echo "FAIL expiry: $(ls "$T/ablauf")"; exit 1; }
echo "dump_test: ok"
