# Untamo production deployment

This directory contains reference deployment artifacts for the self-contained
Rust backend. The backend serves the embedded web frontend, REST/WebSocket
sync, audio resources, and (when configured) the FCM/Web Push wake-up sender.

## Files

- `Dockerfile` — multi-stage build for `untamo_server`.
- `docker-compose.yml` — single-service Compose deployment with a persistent
  volume for the local SQLite/libSQL database and settings.
- `.env.example` — production environment template.
- `untamo.service` — hardened systemd unit for bare-metal/VM installs.
- `Caddyfile` — TLS reverse-proxy example (Caddy handles WebSockets).
- `backup.sh` — online SQLite backup using `sqlite3 .backup`.

## Secrets and configuration

Copy `.env.example` to `.env` (Docker) or `/etc/untamo/untamo.env` (systemd),
set permissions to `0600`, and fill in at least:

```sh
printf 'base64:%s\n' "$(openssl rand -base64 32)"   # APP_KEY
```

Set `APP_ENV=production`, `APP_DEBUG=false`, and `APP_URL=https://your-domain`.
Never commit the real `.env`, FCM service-account JSON, or VAPID private key.
For remote Turso, set `TURSO_DATABASE_URL` and `TURSO_AUTH_TOKEN`; for local
storage keep `DATABASE_URL=sqlite://...`.

The backend applies pending migrations automatically on startup.

## Docker Compose

```sh
cd deploy
cp .env.example .env
chmod 600 .env
$EDITOR .env
docker compose up -d --build
docker compose ps
curl -fsS http://127.0.0.1:3001/up
```

The compose file binds port 3001 to `127.0.0.1`; expose it through a TLS reverse
proxy rather than directly to the internet. State lives in the
`untamo-data` volume (`/var/lib/untamo`).

Upgrade:

```sh
git pull
cd deploy
docker compose up -d --build
docker compose logs --tail=100 untamo
```

## systemd (bare metal/VM)

```sh
sudo useradd --system --home-dir /var/lib/untamo --shell /usr/sbin/nologin untamo
sudo mkdir -p /var/lib/untamo/storage/app /etc/untamo
sudo chown -R untamo:untamo /var/lib/untamo
sudo install -m 0755 backend/target/release/untamo_server /usr/local/bin/untamo_server
sudo install -m 0644 deploy/untamo.service /etc/systemd/system/untamo.service
sudo install -m 0600 deploy/.env.example /etc/untamo/untamo.env
sudo $EDITOR /etc/untamo/untamo.env
sudo systemctl daemon-reload
sudo systemctl enable --now untamo
sudo systemctl status untamo
curl -fsS http://127.0.0.1:3001/up
```

`WorkingDirectory=/var/lib/untamo` keeps `storage/app/settings.json` and the
local database under the writable state directory. Adjust `ExecStart` if the
binary is installed elsewhere.

## TLS reverse proxy and WebSockets

Use HTTPS in production: browsers require a secure origin for Web Push and
camera QR scanning, and Android cleartext traffic is restricted to localhost
and the emulator loopback. `Caddyfile` is a minimal example:

```caddyfile
alarm.example.com {
    encode zstd gzip
    reverse_proxy 127.0.0.1:3001
}
```

For nginx, proxy `Upgrade`/`Connection` headers on `/action/` and
`/register-check`, disable buffering for those WebSocket routes, and forward
the original host/proto (`X-Forwarded-Host`, `X-Forwarded-Proto`). The backend
uses those headers to rewrite embedded frontend links for subpath/proxy
deployments. Restrict `UNTAMO_CORS_ORIGINS` to explicit extra origins only.

## Health and alerting

- `GET /up` — framework liveness endpoint (no auth).
- `GET /ping` — lightweight application ping.
- `GET /admin/push-status` — owner-authenticated push health/metrics (requires
  `token` and `adminToken`); see `../android/README.md` for alert guidance.

Alert on `configErrors`, `lastError`, sustained `deliveryFailures`, stalled
`lastSuccessAt`, and unexpected subscription/bridge drops. Keep alerts
best-effort: local alarms on Android/desktop/web still run without push.

## Backups and restore

For local SQLite/libSQL, take online backups with:

```sh
./deploy/backup.sh /var/lib/untamo/storage/app/untamo.db /var/backups/untamo
```

For Docker Compose, run the script inside the container or copy the database
from the volume after stopping briefly, or run `sqlite3` against a mounted
volume path. Keep backups off-host and test restores periodically. The
database contains users, password hashes, alarms, devices, timers, sessions,
and push subscriptions; settings live in `storage/app/settings.json`. Back up
both when using local storage. Remote Turso databases should use Turso's
backup/point-in-time restore facilities.

To restore: stop the service, replace `storage/app/untamo.db` (and
`settings.json` if applicable) with the backup, ensure ownership matches the
service user, then start the service. Startup migrations are forward-only, so
restore a backup taken with the matching or newer schema before downgrading.

## Push and VAPID rotation

Enable push only when you have a public HTTPS origin and credentials. See
[`../android/README.md#background-sync--fcm-setup`](../android/README.md#background-sync--fcm-setup)
for the full Firebase, service-account, Android build, verification, and
troubleshooting checklist.

- Android FCM bridge: set `AUTOPUSH_ENABLED=true`, `AUTOPUSH_ENDPOINT_URL` to
  the public backend origin, `AUTOPUSH_APP_ID`, VAPID key pair/subject, and
  `AUTOPUSH_FCM_CREDENTIALS` (service-account JSON path/raw/map).
- Browser Web Push: same VAPID settings; the web Settings toggle subscribes
  through the browser's push service.
- Keep VAPID keys stable across restarts. Rotating VAPID keys invalidates
  existing browser subscriptions; clients must disable/re-enable Background
  sync (and Android devices re-register through the bridge) after rotation.
- Do not expose FCM service-account JSON, VAPID private keys, or session tokens
  in logs, backups, or the admin API.
