#!/usr/bin/env bash
# Read-only check after a rollout (BA-43), from the Werkstatt: old backup timer gone, age limit
# installed, exactly one dump, server healthy. Exit 0 = all ok.
set -euo pipefail
HOST="$(werkstatt-zugang wert ssh-deploy host)"
eval "$(ssh-agent -s)" >/dev/null
trap 'ssh-agent -k >/dev/null' EXIT
ssh-add -q - <<<"$(werkstatt-zugang wert ssh-deploy schluessel)" 2>/dev/null
ssh -o BatchMode=yes "root@$HOST" bash -s <<'LXC'
rc=0
pruefe() { if eval "$2"; then echo "ok    $1"; else echo "FAIL  $1"; rc=1; fi; }
pruefe "backup timer and service gone" '[[ -z $(systemctl list-unit-files --no-legend "sicherer-chat-backup.*") ]]'
pruefe "age limit installed" 'grep -q "m:6d" /etc/tmpfiles.d/sicherer-chat.conf 2>/dev/null'
pruefe "daily cleanup active" 'systemctl is-active --quiet systemd-tmpfiles-clean.timer'
pruefe "exactly one dump file" '[[ $(find /var/backups/sicherer-chat -type f | wc -l) == 1 ]]'
pruefe "no dump older than 7 days" '[[ -z $(find /var/backups/sicherer-chat -type f -mmin +10080) ]]'
pruefe "server healthy" '[[ $(cd /opt/sicherer-chat && docker compose ps --format "{{.Health}}" server) == healthy ]]'
exit $rc
LXC
