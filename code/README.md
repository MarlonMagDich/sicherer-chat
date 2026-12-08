# Code

The project's code is located here.

## Operations (BA-11)
Production: https://chat.marlonmagdich.de – LXC 114 `sicherer-chat` (192.168.2.242, Debian 13, Docker), `/opt/sicherer-chat`, compose stack `server` + `cloudflared`. Only the Cloudflare tunnel reaches the app; no router port, the server port is bound to 127.0.0.1, nftables (`inet werkstatt`) allows only SSH from the LAN.

- **Web client off (BA-17):** the server serves only `/` (German notice), `/impressum`, `/datenschutz`, `/seiten_1.css` (compiled in from `crates/server/seiten/`; rename the CSS on every change) and `/api/*`. `web/` is kept **read-only** as port reference for the native apps until BA-19 ends – do not change or build it; `pruefen.sh` no longer runs npm. Web release signing (BA-10: `release/`, `versionen.json`, `werkzeuge/release.mjs`) is historic; `build/`, `app/` (Capacitor), the Android CI workflow and `scripts/release-signieren.sh` were removed (git history has them). `cloudflare/tunnel.sh --pruefen` still compares the old signed manifest and fails now.
- **Deploy:** `werkstatt deployen sicherer-chat produktiv` (mirrors main; `nach_deploy` installs the backup timer and runs `docker compose up -d --build`). The image contains only the server binary.
- **Secrets / first setup:** `bash scripts/setup-env.sh` renders `daten/` (10001, 700), `.env` (`CHAT_VAPID_PRIVAT` from vault entry `vapid`) and `tunnel.token` (entry `cloudflare-tunnel`); kept across deploys (`ausnahmen`).
- **Tunnel:** `bash cloudflare/tunnel.sh` (idempotent: tunnel, CNAME `chat`, page rules), `--pruefen` (every signed file served unchanged, `/api` not cached), `--liste`, `--entfernen` (rollback).
- **Invites:** on the LXC `cd /opt/sicherer-chat && docker compose exec -T server /app/server einladung`; revoke one with `… /app/server einladung zurueckziehen <code|id>` (BA-17; the bootstrap invite `erste-einladung` was already redeemed).
- **Backup / restore:** `sicherer-chat-backup.timer` daily ~03:40, `sqlite3 .backup` of `daten/chat.db` to `/var/backups/sicherer-chat/` (14 kept, root only). Restore: `bash /opt/sicherer-chat/scripts/restore.sh /var/backups/sicherer-chat/chat-<stamp>.db` (keeps the old DB, waits for health).
- **Checks:** `curl https://chat.marlonmagdich.de/api/gesundheit`; container health `docker compose ps`; acceptance `EINLADUNGEN=<6 codes> node tests/browser_produktion.mjs https://chat.marlonmagdich.de <dir>` (deletes its test accounts).
- **Rollback:** `cloudflare/tunnel.sh --entfernen`, `docker compose down` on the LXC; keep the LXC until the admin decides.
