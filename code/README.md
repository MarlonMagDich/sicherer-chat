# Code

The project's code is located here.

## Operations (BA-11)
Production: https://chat.marlonmagdich.de – LXC 114 `sicherer-chat` (192.168.2.242, Debian 13, Docker), `/opt/sicherer-chat`, compose stack `server` + `cloudflared`. Only the Cloudflare tunnel reaches the app; no router port, the server port is bound to 127.0.0.1, nftables (`inet werkstatt`) allows only SSH from the LAN.

- **Release (every change under `web/` or `crates/kern/`):** commit, then `bash scripts/release-signieren.sh` – builds HEAD here and on the LXC, signs the local dist only if both are byte-identical, writes `release/` and `versionen.json`; commit those. Bump `web/package.json` version and add notes to `web/versionshinweise.json` first (a version is never signed twice). After the steering service pushed: `bash scripts/release-signieren.sh --github` (or `release.mjs veroeffentlichen` on that dist) creates the GitHub release with the hash list.
- **Deploy:** `werkstatt deployen sicherer-chat produktiv` (mirrors main; `nach_deploy` installs the backup timer and runs `docker compose up -d --build`). The image build fails – and the old container keeps running – if the dist does not match `release/manifest.sig.json`.
- **Secrets / first setup:** `bash scripts/setup-env.sh` renders `daten/` (10001, 700), `.env` (`CHAT_VAPID_PRIVAT` from vault entry `vapid`) and `tunnel.token` (entry `cloudflare-tunnel`); kept across deploys (`ausnahmen`).
- **Tunnel:** `bash cloudflare/tunnel.sh` (idempotent: tunnel, CNAME `chat`, page rules), `--pruefen` (every signed file served unchanged, `/api` not cached), `--liste`, `--entfernen` (rollback).
- **Invites:** on the LXC `cd /opt/sicherer-chat && docker compose exec -T server /app/server einladung`; the bootstrap invite is vault entry `erste-einladung`.
- **Backup / restore:** `sicherer-chat-backup.timer` daily ~03:40, `sqlite3 .backup` of `daten/chat.db` to `/var/backups/sicherer-chat/` (14 kept, root only). Restore: `bash /opt/sicherer-chat/scripts/restore.sh /var/backups/sicherer-chat/chat-<stamp>.db` (keeps the old DB, waits for health).
- **Checks:** `curl https://chat.marlonmagdich.de/api/gesundheit`; container health `docker compose ps`; acceptance `EINLADUNGEN=<6 codes> node tests/browser_produktion.mjs https://chat.marlonmagdich.de <dir>` (deletes its test accounts).
- **Rollback:** `cloudflare/tunnel.sh --entfernen`, `docker compose down` on the LXC; keep the LXC until the admin decides.
