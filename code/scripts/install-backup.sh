#!/usr/bin/env bash
# Installs/updates the daily backup timer on the LXC (called by `nach_deploy`, BA-11 T06).
set -euo pipefail
cd "$(dirname "$0")"
command -v sqlite3 >/dev/null || { echo "sqlite3 missing on the LXC" >&2; exit 1; }
# The sandboxed unit (ProtectSystem=strict, ReadWritePaths) does not start without this directory.
install -d -m 700 /var/backups/sicherer-chat
changed=0
for u in sicherer-chat-backup.service sicherer-chat-backup.timer; do
	if ! cmp -s "systemd/$u" "/etc/systemd/system/$u"; then
		install -m 644 "systemd/$u" "/etc/systemd/system/$u"
		changed=1
	fi
done
if ((changed)); then systemctl daemon-reload; fi
systemctl enable --now sicherer-chat-backup.timer >/dev/null 2>&1
echo "Backup timer active: $(systemctl is-active sicherer-chat-backup.timer)"
# Backup before every rollout (runs before the new server migrates the DB); a failure stops the deploy.
systemctl start sicherer-chat-backup.service || {
	journalctl -u sicherer-chat-backup.service -n 5 --no-pager -o cat >&2
	echo "Backup failed, rollout stopped" >&2
	exit 1
}
echo "Backup before rollout: $(ls -1t /var/backups/sicherer-chat/chat-*.db 2>/dev/null | head -n 1)"
