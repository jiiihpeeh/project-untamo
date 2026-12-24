# Observability and reliability signals

Status: inventory/design for `REVIEW_TODO.md` **P1.3**  
Last updated: 2026-12-24

## Existing signal inventory

| Area | Signal / location | Fields | Visibility | Notes |
| --- | --- | --- | --- | --- |
| Backend health | `GET /up`, `GET /ping` | liveness/status | Public/reverse proxy | Does not prove alarm delivery |
| Push health | `GET /admin/push-status` | enabled/provider config, bridge/subscription counts, pending deliveries, delivery attempts/successes/failures/retries/pruned, config errors, delivery latency last/max/average, last success/failure/error | Owner-authenticated | Documented in `android/README.md` |
| Reliability counters | `GET /admin/reliability-status` | process-local counters for auth failures, sync requests/failures, alarm/device/timer creates/updates/deletes, alarm create/update/delete failures, WS connections/reconnects/auth failures/client/slow/server/session closures | Owner-authenticated | Aggregate only; no user/alarm/token identifiers |
| Backend logs | `tracing` JSON/line logs | request/error context, push config errors, QR/session events | Server/log collector | Secret redaction improved; no alarm firing metrics |
| Wire diagnostics | `untamo_wire` target (debug builds) | route, CBOR/JSON mode, status, byte sizes | Server/native/desktop logs | Release builds omit request/response diagnostics |
| Desktop scheduler | `scheduler.log`, `app.log` beside `state.json` | sync outcome, scheduled/due alarms and timers, launch decisions, errors | Local filesystem only | Useful for support, not aggregated |
| Desktop UI/runtime | `tracing` logs | lock checks, sync failures, platform/audio errors | Local logs | No counters |
| Android alarm scheduling | `dumpsys alarm`, `dumpsys notification`, logcat | registered alarms, firing/notification state | Device-local via ADB | `AlarmScheduler` uses SharedPreferences for pending snapshot/fired occurrences |
| Android sync | `BaselineSync.statusJson`, `dumpsys jobscheduler`, WorkManager diagnostics | last sync time/status/message/pending | Device-local | Not uploaded |
| Android push | `PushManager.statusJson`, `/admin/push-status` | registration state, last sync/error, server delivery counters | Device + owner API | Correlate by timestamp |
| Android startup/config errors | `tracing`/logcat | configuration, JNI, permission, rendering errors | Device-local | No crash/metric backend |
| Web | `[wire]` console logs (debug), visible toast/UI states | transport mode, failures, settings/status | Browser console | No durable telemetry |
| Tests/snapshots | test names and logs | regression evidence | CI | Not runtime observability |

### Blind spots

- Client events are emitted locally, but there is no cross-device aggregation
  or durable metrics store for them (including sync age/pending age, scheduling
  failures, and WebSocket reconnect outcomes).
- No automatic correlation ID spanning client mutation → sync/push → other
  client application.
- A JSONL snapshot collector (`deploy/collect-metrics.py`) persists allowlisted
  numeric push/reliability counters with timestamps and is tested in CI, but
  there is no bundled dashboard/visualization configuration and no production
  scrape cadence/retention deployment yet. Process-local counters still reset on
  backend restart; history exists only from collected snapshots.
- Server log rotation/retention is configured at deployment time
  (systemd/journald or Docker log driver) and must be verified there; local
  desktop logs are bounded by rotation, while Android logcat/web console are
  OS/browser-managed.
- No privacy-reviewed opt-in client diagnostics upload.

## Implemented client/local structured events (2026-12-24)

Structured tracing/log events use target `untamo_reliability` on desktop/core and
`UntamoReliability` tag on Android logcat:

- Sync: `sync_attempt` and `sync_result` (`trigger`, `outcome`, `duration_ms`,
  pending/flushed counts, retryable, `pending_offline`, `oldest_pending_age_ms`,
  `last_sync_age_ms`) from core; WorkManager status event from Android baseline
  sync (including previous-success age). `PersistedState.last_sync_ms` records
  the last successful snapshot sync.
- WebSocket client lifecycle: `ws_connect_attempt`, `ws_connect_result`
  (`outcome=connected/error/unauthorized`, attempt, reconnect, duration_ms), and
  `ws_disconnected` (`reason=pair_send_failed/connection_lost`) from core; no
  tokens or URL paths.
- Sync conflict/merge: `sync_conflict` (`outcome`: local offline retained,
  server replaced offline, stale/duplicate ignored, stale/deleted response
  ignored, removed-device pending changes reconciled) and `sync_merge` counters
  for offline-edit resolution.
- Sync session expiry: `sync_session_expired`
  (`outcome=pending_offline_changes_discarded`, `pending_discarded` count) when a
  `401` clears queued offline work.
- Desktop scheduler/watcher: `alarm_scheduled`, `alarm_rescheduled`,
  `alarm_fired` (`wake_source`, `lateness_ms`), `alarm_scheduling_failure`
  (stage/error), and `reminder_scheduling_failure`.
- Android alarms: `alarm_scheduled`, `alarm_rescheduled`
  (`reason=exact_alarm_permission`, fallback), `alarm_scheduling_failure`
  (compute/set stages), `alarm_fired` (`wake_source=alarmmanager`,
  `lateness_ms`), `alarm_missed` (`reason=stale_or_invalid`),
  `alarm_playback_failure`/`alarm_failure` (audio/launch stages), and
  rejected/action events; only error class names, never alarm data.

These events contain enums, timestamps, counts, and durations only: no alarm
labels, emails, device names, session tokens, or WebSocket/push secrets.

## Implemented server-side counters (2026-12-24)

Owner-authenticated `GET /admin/reliability-status` (requires `token` and
`adminToken`) returns JSON counters:

- `authFailures`, `syncRequests`, `syncFailures`
- `alarmCreates`, `alarmUpdates`, `alarmDeletes`
- `alarmCreateFailures`, `alarmUpdateFailures`, `alarmDeleteFailures`
- `deviceCreates`, `deviceUpdates`, `deviceDeletes`
- `timerCreates`, `timerUpdates`, `timerDeletes`
- `wsConnections`, `wsReconnects`, `wsAuthFailures`, `wsClientClosed`,
  `wsSlowDisconnects`, `wsServerClosed`, `wsSessionClosed`

`/admin/push-status` also exposes `lastDeliveryLatencyMs`,
`maxDeliveryLatencyMs`, and `averageDeliveryLatencyMs` for delivery attempts
(measured around the provider request, excluding debounce/retry backoff).

These are process-local atomics for the reference single-instance deployment and
contain no user, alarm, device, or token data. Restarting the backend resets
them; use `deploy/collect-metrics.py` to retain periodic snapshots. Use live
counters for troubleshooting/initial alerting and collected JSONL snapshots for
history/dashboards.

## Structured event schema (planned for client-side expansion)

Events must never include alarm labels, email addresses, session/WS/push tokens,
device names, or raw payloads. Use opaque ids where correlation is needed, and
only with user opt-in if uploaded.

| Event | Required fields | Privacy rule |
| --- | --- | --- |
| `alarm_scheduled` | platform, source (`persist/sync/edit/boot`), schedule kind (`once/daily/weekly/yearly/snooze`), lead_ms_bucket | No alarm id/label/timezone name |
| `alarm_rescheduled` | platform, reason (`edit/delete/disable/time_change/timezone/reboot/sync`), outcome | No contents |
| `alarm_fired` | platform, wake_source (`timer/alarmmanager/boot/service/focus`), lateness_ms_bucket | No alarm contents; local timestamp |
| `alarm_missed` | platform, reason_bucket (`process_dead/permission/doze/browser_closed/catch_up_expired`) | No contents |
| `alarm_scheduling_failure` | platform, stage (`compute_next/set_alarm/alarm_foreground_spawn/background_scheduler_spawn`), error class | No alarm id/label |
| `alarm_playback_failure` | platform, stage (`audio_start`), error class | No contents |
| `alarm_action` | action (`stop/snooze/dismiss`), source (`ui/notification/headless`) | No alarm id |
| `sync_attempt` | trigger (`startup/online/push/timer/manual`), transport (`cbor/json`), pending_offline, oldest_pending_age_ms, last_sync_age_ms | No user/email/token |
| `sync_result` | outcome (`updated/unauthorized/error`), retryable, pending count bucket, duration_ms, pending_offline, ages | No error text in metrics |
| `sync_conflict` | resolution (`local_won/server_won/deleted/duplicate_ignored/removed_device_pending_changes_reconciled`) | No alarm content |
| `sync_session_expired` | outcome, pending_discarded count | No user id/email/token |
| `ws_connect_attempt` / `ws_connect_result` | route, outcome, attempt, reconnect, duration_ms | No token/path secret |
| `ws_disconnected` | route, reason | No token/payload |
| `push_delivery` | `/admin/push-status` counters including delivery latency | Existing redaction rules |

For local debugging, structured tracing logs may include an opaque session-local
request/event id but must still exclude secrets and payload contents.

## Offline-client reporting policy

- Desktop, Android, and web diagnostics remain **local-only** by default.
- Support flows can export/read local logs/snapshots with explicit user action;
  uploaded logs must be redacted of tokens, emails, and alarm labels.
- Backend-visible metrics cover server mutations, push delivery, sync requests,
  and WebSocket connection health; they do not claim to measure events that
  occurred while a client was offline.
- Any future automatic client telemetry upload requires opt-in, documented
  retention, and a privacy review.

## Alert thresholds and response runbook

Use `/admin/push-status` for server-side push health now and add dashboards as
client/server metrics are implemented:

- **Push config errors > 0:** inspect backend logs and `AUTOPUSH_*`/FCM
  credentials; push disabled does not stop local alarms.
- **Push delivery failures rising or last success stale:** verify FCM/autopush
  credentials, endpoint allowlist, subscription counts, and recent bridge
  registrations; check device Doze/battery settings.
- **Sync failures or age spike:** inspect `syncFailures`/`syncRequests` on
  `/admin/reliability-status`, client `sync_result` events (`last_sync_age_ms`,
  `pending_offline`, `oldest_pending_age_ms`), and backend 5xx/auth logs; clients
  retain offline edits and retry, while `401` clears sessions and pending work.
- **Alarm mutation failures:** inspect `alarmCreateFailures`,
  `alarmUpdateFailures`, and `alarmDeleteFailures` on
  `/admin/reliability-status`; compare with successful mutation counters and
  handler/database logs.
- **Auth/WebSocket failures:** inspect `authFailures`, `wsAuthFailures`,
  `wsSessionClosed`, `wsClientClosed`, `wsServerClosed`, `wsSlowDisconnects`,
  `wsReconnects`, and recent logs; distinguish expired/revoked sessions from
  deployment/proxy problems or slow consumers.
- **Client alarm missed/late:** collect device-local `dumpsys alarm`,
  scheduler/logcat/app logs and battery/exact-alarm permission state; check
  whether the failure is OS restriction, stale schedule, or missed catch-up.
  Suggested investigation thresholds (calibrate during device runs):
  - desktop/Android `lateness_ms > 15_000` or any `alarm_missed` event;
  - repeated sync `outcome=error` / rising `syncFailures` over a 15-minute
    window;
  - `authFailures` or `wsAuthFailures` rising sharply versus baseline (may
    indicate expired-session churn, credential attack, or proxy issues);
  - push delivery failures or stale `lastSuccessAt` (see push guidance).

## Executable alert checks (2026-12-24)

`deploy/check-health.py` evaluates `/admin/push-status` and
`/admin/reliability-status` against thresholds for push config/delivery
failures, stale push success, sync failure ratio/count, and auth/WebSocket
failure counts. Unit tests in `deploy/test_check_health.py` cover healthy and
failing cases and run in CI deploy-config validation. It is suitable for cron,
systemd timers, or monitoring probes.

## Durable metrics snapshots (2026-12-24)

`deploy/collect-metrics.py` fetches the owner endpoints and appends one JSONL
record per run containing `ts` plus allowlisted aggregate numeric fields only
(no `lastError`, tokens, emails, alarm contents, or arbitrary response strings).
Files are created/appended with `0600`; failed fetches exit non-zero without
appending partial data. Tests in `deploy/test_collect_metrics.py` verify
allowlisting, secret exclusion, permissions, append behavior, and failure
handling in CI.

Example cron run (every 5 minutes, tokens from a protected environment/secret
store rather than literal crontab text):

```cron
*/5 * * * * /usr/local/bin/collect-metrics.py --base-url https://alarm.example.com --token "$UNTAMO_SESSION_TOKEN" --admin-token "$UNTAMO_ADMIN_TOKEN" --output /var/lib/untamo/metrics/metrics.jsonl
```

Retain/rotate the JSONL file with the host's log-rotation policy and feed it to
the deployment's chosen dashboard or metrics pipeline (for example a
JSONL/Prometheus exporter or log/metric collector).

## Log retention and redaction (2026-12-24)

- **Server logs:** emit to stdout/stderr; the deployment owns retention and
  rotation. For systemd/journald set `SystemMaxUse`/`MaxRetentionSec` on
  `journald.conf`; for Docker configure a `json-file` (or other) log driver with
  `max-size`/`max-file`. Recommendations: retain operational logs 14–30 days,
  restrict access, and avoid capturing request bodies/tokens.
- **Desktop logs:** `app.log` and `scheduler.log` beside `state.json` rotate to
  `<name>.1` at 5 MiB before the next detached launch (one previous file kept,
  bounding each log to ~10 MiB); users/support can delete both.
- **Android:** logcat is OS ring-buffer managed. Reliability events use the
  `UntamoReliability` tag with enums/counts/durations and error class names only;
  support log exports must redact tokens/emails/alarm labels before sharing.
- **Web:** `[wire]` logs are debug-only and include route/format/byte counts, not
  tokens or payloads; browser console history is ephemeral/cleared with browser
  data.
- **Redaction tests:** core tests capture tracing output and assert tokens,
  emails, alarm labels, device names, and WebSocket tokens are absent
  (`sync_logs_redact_tokens_emails_and_alarm_content`,
  `expired_session_log_redacts_secrets_and_pending_count`,
  `action_socket_loop_stops_after_unauthorized_handshake`). Backend
  `tests/log_redaction.rs` captures handler/QR logs and asserts email, password,
  session/WS/pairing tokens, and QR payloads are absent; aggregate metric
  responses are separately covered by ownership/redaction tests.
- No automatic client log upload exists; any future upload requires opt-in,
  documented retention, and a privacy review.

## Next implementation steps

1. Provide/configure a dashboard or metrics pipeline on top of the JSONL
   snapshots and aggregate local client signals without exposing tokens, alarms,
   or personal data; schedule the collector in production.
2. Run alert checks against a production-style deployment and tune thresholds,
   including verifying configured server log rotation/retention.
