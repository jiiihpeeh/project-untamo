# Disaster-recovery drill record

Status: completed local drill for `REVIEW_TODO.md` P2.2  
Date: 2026-12-24

## Scope and environment

- Backend binary: local debug build from the current working tree
  (`backend/target/debug/untamo_server`), single local SQLite/libSQL database,
  `APP_ENV=production`, local filesystem settings storage.
- OS/tooling: local Linux host, Python 3 `sqlite3` online backup API,
  checked-in `deploy/restore.sh` helper.
- Simulated failure: original application data directory discarded; restore
  performed into a clean data directory without the original database/settings.
- Push was disabled for the server run, so a representative
  `push_subscriptions` row (valid user/session references) was seeded directly
  before backup to verify relational preservation; live FCM/Web Push delivery
  after restore was not exercised.

## Drill procedure

1. Started a fresh backend with an isolated database and settings directory.
2. Seeded:
   - owner account and login session;
   - one device (`DR Phone`);
   - one daily alarm (`DR Alarm`) attached to that device;
   - one running countdown timer attached to that device;
   - custom web colors (`DrTheme`);
   - owner settings (`dr-settings@example.com`, sender identity/server);
   - one push subscription row referencing the user/session.
3. Stopped the source backend and created an online-consistent SQLite backup
   using `sqlite3.Connection.backup` (equivalent to `sqlite3 .backup`). Copied
   `storage/app/settings.json` into the backup set and set `0600` permissions.
4. Restored with:
   ```sh
   ./deploy/restore.sh backup/untamo-dr.db restored/storage/app/untamo.db \
     backup/settings.json restored/storage/app/settings.json
   ```
5. Verified restored database `PRAGMA integrity_check = ok`, migration column
   presence (`alarms.ClientKey`), and push subscription row count.
6. Started the restored backend from the clean directory with the same
   `APP_KEY` and deployment configuration.
7. Verified existing session validity, login, `/api/update` relationships,
   timers, web colors, owner settings, push row presence, and a new post-restore
   write.

## Results

| Check | Result |
| --- | --- |
| Restore helper execution | Passed |
| SQLite integrity check | `ok` |
| Existing session token after restore | Valid (`/api/user` returned original account) |
| Login with original password | Passed |
| User → device → alarm relationship | Preserved |
| User → device → timer relationship | Preserved |
| Custom web colors | Preserved |
| Owner settings (`settings.json`) | Preserved and readable via admin API |
| Admin session token after restore | Still valid within its 10-minute expiry |
| Push subscription row | Preserved (1 row; relational user/session references intact) |
| Schema/migrations state | Restored; `alarms.ClientKey` present |
| New write after restore | Passed |
| Restore script duration | ~0.06 s |
| Restored backend startup to `/up` ready | ~0.21 s |
| Failed steps / rollback needed | None |

Local timings exclude backup transfer/copy duration, filesystem sync, process
manager restart, DNS/TLS, and remote Turso restore time.

## Recovery objectives and limitations

- **RPO:** last completed database backup plus `settings.json` snapshot. Any
  edits after that backup are lost; offline clients retain pending edits and may
  resync after reconnect, but server-side changes after the backup point are
  gone.
- **RTO:** in this local drill, under one second to restore files and become
  HTTP-ready. Production RTO depends on host/volume provisioning, secret
  availability, container/orchestrator startup, and backup transfer time.
- **Secret consistency:** restore uses the same `APP_KEY`, push credentials,
  VAPID keys, SMTP settings, Turso token, and FCM service-account files as the
  source deployment. Rotating a secret after restore requires client
  re-registration/re-authentication as documented in `deploy/README.md`.
- **Forward-only migrations:** restoring a backup older than the current schema
  is allowed only if startup migrations can forward-migrate it; rolling back to
  an older binary requires a matching or older-schema backup.
- **Remote Turso:** use the provider's point-in-time/backup restore mechanism;
  the local file helper does not apply.
- **Push delivery:** the subscription row survived, but a real end-to-end
  FCM/autopush delivery test after restore still depends on production
  credentials and Android hardware verification.
- **Rollback:** `deploy/restore.sh` preserves any pre-existing target database
  and settings as `.pre-restore-<timestamp>` files. If validation fails, stop
  the service and copy those files back.

## Automated verification (2026-12-24)

`deploy/test_backup_restore.py` (run in the CI `deploy-config` job) now covers:

- online backup via `backup.sh` (CLI with Python `sqlite3` fallback), `0600`
  permissions, and integrity/row-count verification;
- restore of database + settings, pre-restore rollback snapshots, and corrupt
  backup rejection without modifying the target;
- migration-failure recovery using a pre-upgrade backup, verifying the
  pre-restore upgraded database snapshot, then rolling the schema forward again
  with the `alarms.ClientKey` migration;
- scheduled backup wrapper, retention pruning per backup type, and offsite/
  encryption hook path propagation.

`deploy/scheduled-backup.sh`, `deploy/prune-backups.sh`,
`deploy/untamo-backup.service`, and `deploy/untamo-backup.timer` provide the
scheduled automation and hook point; production offsite/encryption execution
and remote Turso point-in-time restore still require the production environment.

## Follow-ups

- Repeat this drill against the production deployment artifacts (Docker volume
  or systemd data directory) and with real encrypted/offsite/shared storage
  configured through `UNTAMO_BACKUP_HOOK`.
- Include a remote Turso restore drill if that backend is used.
- Add a real end-to-end alarm sync check after restore.
