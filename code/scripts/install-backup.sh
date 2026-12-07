#!/usr/bin/env bash
# Installs/updates the daily backup timer on the LXC (called by `nach_deploy`, BA-11 T06).
set -euo pipefail
cd "$(dirname "$0")"
command -v sqlite3 >/dev/null || { echo "sqlite3 missing on the LXC" >&2; exit 1; }
changed=0
for u in sicherer-chat-backup.service sicherer-chat-backup.timer; do
	if ! cmp -s "systemd/$u" "/etc/systemd/system/$u"; then
		install -m 644 "systemd/$u" "/etc/systemd/system/$u"
		changed=1
	fi
done
((changed)) && systemctl daemon-reload
systemctl enable --now sicherer-chat-backup.timer >/dev/null 2>&1
echo "Backup timer active: $(systemctl is-active sicherer-chat-backup.timer)"
