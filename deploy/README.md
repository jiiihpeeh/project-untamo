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
- `backup.sh` — online SQLite backup using `sqlite3 .backup` (Python `sqlite3` fallback when the CLI is unavailable).
- `restore.sh` — local database/settings restore helper with integrity check and pre-restore snapshots.
- `prune-backups.sh` — keeps the newest N database/settings backups.
- `scheduled-backup.sh` — database + settings snapshot wrapper, retention pruning, and optional offsite/encryption hook.
- `untamo-backup.service` / `untamo-backup.timer` — example daily systemd backup units.
- `check-health.py` — owner-authenticated alert-threshold evaluator for `/admin/push-status` and `/admin/reliability-status`; tested by `test_check_health.py`.
- `collect-metrics.py` — appends allowlisted aggregate push/reliability counters as privacy-safe JSONL history; tested by `test_collect_metrics.py`.
- `test_backup_restore.py` — integration tests for backup, restore, corrupt-backup rejection, migration rollback/roll-forward, retention, and hook execution.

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

Set `UNTAMO_SERVER_URL=https://your-domain` so QR pairing payloads embed the
public DNS address even when the backend only sees loopback requests from a
reverse proxy.

Set `UNTAMO_TRUSTED_PROXIES` to the reverse proxy addresses/networks
(comma-separated IPs/CIDRs). For Caddy or nginx on the same host use
`127.0.0.1,::1`; for Docker Compose use your bridge network (for example
`172.16.0.0/12`). Without this, forwarded headers are discarded and all clients
share a single IP for rate limiting. Leave it empty when the backend is exposed
directly.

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
- `GET /admin/reliability-status` — owner-authenticated aggregate counters for
  auth failures, sync requests/failures, alarm/device/timer mutations, and
  WebSocket connections/session closures (process-local; no PII). See
  [`../docs/OBSERVABILITY.md`](../docs/OBSERVABILITY.md).

Alert on `configErrors`, `lastError`, sustained `deliveryFailures`, stalled
`lastSuccessAt`, and unexpected subscription/bridge drops. Keep alerts
best-effort: local alarms on Android/desktop/web still run without push.

`check-health.py` evaluates those counters plus `/admin/reliability-status`
against configurable thresholds and exits non-zero on findings:

```sh
python3 deploy/check-health.py \
  --base-url https://alarm.example.com \
  --token "$UNTAMO_SESSION_TOKEN" \
  --admin-token "$UNTAMO_ADMIN_TOKEN"
```

Thresholds are CLI flags (for example `--max-sync-failure-ratio 0.2`,
`--stale-push-seconds 3600`); see `--help`. It prints only aggregate finding
messages, never response payloads or secrets.

For durable history/dashboards, append privacy-safe snapshots with:

```sh
python3 deploy/collect-metrics.py \
  --base-url https://alarm.example.com \
  --token "$UNTAMO_SESSION_TOKEN" \
  --admin-token "$UNTAMO_ADMIN_TOKEN" \
  --output /var/lib/untamo/metrics/metrics.jsonl
```

Run it from cron/systemd every 5 minutes; output is JSONL with `ts` and
allowlisted aggregate numeric fields only (`0600` permissions), suitable for a
metrics/log pipeline or dashboard exporter. Rotate/retain the file with host log
rotation and keep tokens in a protected environment file/secret store.

## Backups and restore

Backup scope:

- local libSQL/SQLite database(s) (users, password hashes, sessions, alarms,
  devices, timers, push subscriptions, web colors, admin sessions);
- `storage/app/settings.json` (owner settings and configured SMTP/owner
  secrets);
- deployment secrets/configuration: `.env`/`untamo.env` (`APP_KEY`, session and
  integration settings), Turso token, VAPID public/private keys, and Firebase
  service-account JSON;
- deployed backend/Android/web version and schema/migration state;
- external push credentials/subscriptions where applicable (Android FCM tokens
  and browser push endpoints are held by push services/clients; re-registration
  may be required after key rotation or restore to a different origin).

For local SQLite/libSQL, take online backups with:

```sh
./deploy/backup.sh /var/lib/untamo/storage/app/untamo.db /var/backups/untamo
```

For scheduled backups including `settings.json`, retention, and an optional
offsite/encryption hook:

```sh
./deploy/scheduled-backup.sh /var/lib/untamo/storage/app /var/backups/untamo 14
```

`prune-backups.sh` keeps the newest 14 `untamo-*.db` and `settings-*.json`
files by default. Set `UNTAMO_BACKUP_HOOK` to a shell command to encrypt/copy
the backup; it receives `UNTAMO_BACKUP_DB` and `UNTAMO_BACKUP_SETTINGS` paths,
for example:

```sh
export UNTAMO_BACKUP_HOOK='restic backup "$UNTAMO_BACKUP_DB" "$UNTAMO_BACKUP_SETTINGS"'
```

For systemd, copy `backup.sh`, `prune-backups.sh`, and
`scheduled-backup.sh` to `/usr/local/lib/untamo/` (owned/readable by the
service user), then:

```sh
sudo install -m 0644 deploy/untamo-backup.service deploy/untamo-backup.timer /etc/systemd/system/
sudo systemctl daemon-reload
sudo systemctl enable --now untamo-backup.timer
```

The service uses `StateDirectory=untamo/backups` and stores backups under
`/var/lib/untamo/backups`.

For cron, create a writable backup directory first, then run the same wrapper
daily as the service user, for example:

```sh
sudo install -d -o untamo -g untamo -m 0700 /var/backups/untamo
```

```cron
15 3 * * * untamo /usr/local/lib/untamo/scheduled-backup.sh /var/lib/untamo/storage/app /var/backups/untamo 14 >> /var/log/untamo-backup.log 2>&1
```

The Docker image includes the backup/restore/prune/scheduled scripts under
`/usr/local/lib/untamo/` plus `sqlite3`. Mount a backup directory writable by
container uid/gid 10001 when using a container job, for example:

```sh
sudo install -d -o 10001 -g 10001 -m 0700 /var/backups/untamo
docker compose run --rm -v /var/backups/untamo:/backups untamo /usr/local/lib/untamo/scheduled-backup.sh /var/lib/untamo/storage/app /backups 14
```

Keep backups off-host, restrict permissions (`0600`), encrypt backups (via the
hook or storage layer), and test restores periodically. Back up both the
database and `storage/app/settings.json` when using local storage. Remote
Turso databases should use Turso's backup/point-in-time restore facilities.

To restore, stop the service first, then use the restore helper:

```sh
./deploy/restore.sh \
  /var/backups/untamo/untamo-<stamp>.db \
  /var/lib/untamo/storage/app/untamo.db \
  /var/backups/untamo/settings-<stamp>.json \
  /var/lib/untamo/storage/app/settings.json
```

The helper verifies `PRAGMA integrity_check` when `sqlite3` is available,
preserves existing target files as `.pre-restore-<timestamp>`, writes restored
files with `0600`, and must be followed by ownership correction for the service
user (for example `chown -R untamo:untamo /var/lib/untamo/storage/app`). Start
the service and verify `/up`, login/session behavior, alarms, devices, timers,
owner settings, push status, and client resync. Restore the same `APP_KEY` and
secrets needed by the backup; rotating VAPID/FCM/SMTP/Turso credentials requires
client re-registration/configuration updates. Startup migrations are
forward-only, so restore a backup matching or older than the running binary's
schema, then roll forward.

### Failed migration recovery

If a forward-only startup migration fails or must be rolled back:

1. Stop the service and preserve the current database (the restore helper also
   creates a `.pre-restore-<timestamp>` snapshot).
2. Restore the last pre-upgrade backup matching the previous binary/schema with
   `restore.sh`; keep the pre-restore snapshot and any newer backup for
   investigation.
3. Deploy the matching previous binary (or fix the migration), start the
   service, and verify `/up`, login/session, alarms, devices, timers, settings,
   and push status.
4. Roll forward only after the fix: start the new binary and confirm migrations
   complete and relationships/data remain intact. Changes made after the
   restored backup point are lost unless separately exported/recovered.

`deploy/test_backup_restore.py` exercises backup/restore, corrupt-backup
rejection, pre-upgrade restore + roll-forward migration, retention, and hook
execution in CI via `python3 -m unittest discover -s deploy -p 'test_*.py'`.

See [`../docs/DISASTER_RECOVERY_DRILL.md`](../docs/DISASTER_RECOVERY_DRILL.md)
for the recorded local drill, observed timings/RPO-RTO, and limitations.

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
