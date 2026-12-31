#!/usr/bin/env bash
# Runs on the LXC before every rollout (`nach_deploy` in projekt.yaml, BA-43): dumps the DB for the
# rollback, before the new server migrates it; a failure stops the deploy. No backups of our own (PBS only).
set -euo pipefail
cd "$(dirname "$0")"
command -v sqlite3 >/dev/null || { echo "sqlite3 missing on the LXC" >&2; exit 1; }
# Remove the daily backup timer of BA-11.
units=(sicherer-chat-backup.timer sicherer-chat-backup.service)
if [[ -e "/etc/systemd/system/${units[0]}" || -e "/etc/systemd/system/${units[1]}" ]]; then
	systemctl disable --now "${units[0]}"
	rm -f "${units[@]/#//etc/systemd/system/}" /var/lib/systemd/timers/stamp-sicherer-chat-backup.timer
	systemctl daemon-reload
	echo "Daily backup timer removed"
fi
# Age limit of the dump, enforced by the system's daily tmpfiles cleanup.
install -m 644 tmpfiles.d/sicherer-chat.conf /etc/tmpfiles.d/sicherer-chat.conf
systemd-tmpfiles --create /etc/tmpfiles.d/sicherer-chat.conf
systemctl is-active --quiet systemd-tmpfiles-clean.timer || {
	echo "systemd-tmpfiles-clean.timer is not active: dumps would never expire, rollout stopped" >&2
	exit 1
}
bash ./backup.sh || { echo "Dump failed, rollout stopped" >&2; exit 1; }
