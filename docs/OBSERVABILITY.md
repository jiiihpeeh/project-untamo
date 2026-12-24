# Observability and reliability signals

Status: inventory/design for `REVIEW_TODO.md` **P1.3**  
Last updated: 2026-12-24

## Existing signal inventory

| Area | Signal / location | Fields | Visibility | Notes |
| --- | --- | --- | --- | --- |
| Backend health | `GET /up`, `GET /ping` | liveness/status | Public/reverse proxy | Does not prove alarm delivery |
| Push health | `GET /admin/push-status` | enabled/provider config, bridge/subscription counts, pending deliveries, delivery attempts/successes/failures/retries/pruned, config errors, last success/failure/error | Owner-authenticated | Documented in `android/README.md` |
| Reliability counters | `GET /admin/reliability-status` | process-local counters for auth failures, sync requests/failures, alarm/device/timer creates/updates/deletes, WS connections/auth failures/session closures | Owner-authenticated | Aggregate only; no user/alarm/token identifiers |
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

- Client events are emitted locally, but there are no aggregated counters yet for
  last successful sync/sync age, pending offline operation age, WebSocket
  reconnect outcomes, explicit alarm scheduling failures, or push delivery
  latency beyond `lastSuccessAt`; current server counters cover mutations, sync
  requests/failures, auth/WS failures, and push delivery.
- No automatic correlation ID spanning client mutation → sync/push → other
  client application.
- No durable metrics store or dashboards; process-local counters reset on restart
  and timestamp metrics are not historical. The alert threshold checker exists but
  has not yet been run against a production-style deployment to tune thresholds.
- No automated server/client log-redaction tests and no defined log
  retention/rotation policy.
- No privacy-reviewed opt-in client diagnostics upload.

## Implemented client/local structured events (2026-12-24)

Structured tracing/log events use target `untamo_reliability` on desktop/core and
`UntamoReliability` tag on Android logcat:

- Sync: `sync_attempt` and `sync_result` (`trigger`, `outcome`, `duration_ms`,
  pending/flushed counts, retryable) from core; WorkManager status event from
  Android baseline sync.
- Sync conflict/merge: `sync_conflict` (`outcome`: local offline retained,
  server replaced offline, stale/duplicate ignored, stale/deleted response
  ignored, removed-device pending changes reconciled) and `sync_merge` counters
  for offline-edit resolution.
- Sync session expiry: `sync_session_expired`
  (`outcome=pending_offline_changes_discarded`, `pending_discarded` count) when a
  `401` clears queued offline work.
- Desktop scheduler/watcher: `alarm_scheduled`, `alarm_rescheduled`,
  `alarm_fired` (`wake_source`, `lateness_ms`).
- Android alarms: `alarm_scheduled`, `alarm_fired` (`wake_source=alarmmanager`,
  `lateness_ms`), `alarm_missed` (`reason=stale_or_invalid`), and rejected/action
  events.

These events contain enums, timestamps, counts, and durations only: no alarm
labels, emails, device names, session tokens, or WebSocket/push secrets.

## Implemented server-side counters (2026-12-24)

Owner-authenticated `GET /admin/reliability-status` (requires `token` and
`adminToken`) returns JSON counters:

- `authFailures`, `syncRequests`, `syncFailures`
- `alarmCreates`, `alarmUpdates`, `alarmDeletes`
- `deviceCreates`, `deviceUpdates`, `deviceDeletes`
- `timerCreates`, `timerUpdates`, `timerDeletes`
- `wsConnections`, `wsAuthFailures`, `wsSessionClosed`

These are process-local atomics for the reference single-instance deployment and
contain no user, alarm, device, or token data. Restarting the backend resets
them. Use them for live troubleshooting/initial alerting; add a durable metrics
store before scaling or historical dashboards.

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
| `alarm_action` | action (`stop/snooze/dismiss`), source (`ui/notification/headless`) | No alarm id |
| `sync_attempt` | trigger (`startup/online/push/timer/manual`), transport (`cbor/json`) | No user/email/token |
| `sync_result` | outcome (`updated/unauthorized/error`), retryable, pending count bucket, duration_ms | No error text in metrics |
| `sync_conflict` | resolution (`local_won/server_won/deleted/duplicate_ignored/removed_device_pending_changes_reconciled`) | No alarm content |
| `sync_session_expired` | outcome, pending_discarded count | No user id/email/token |
| `push_delivery` | existing `/admin/push-status` counters | Existing redaction rules |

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
- **Sync failures spike:** inspect `syncFailures`/`syncRequests` on
  `/admin/reliability-status` and backend 5xx/auth logs; clients retain offline
  edits and retry, while `401` clears sessions.
- **Auth/WebSocket failures:** inspect `authFailures`, `wsAuthFailures`,
  `wsSessionClosed`, and recent logs; distinguish expired/revoked sessions from
  deployment/proxy problems.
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
systemd timers, or monitoring probes; dashboards still require a durable metrics
store.

## Next implementation steps

1. Add remaining review-requested signals: last successful sync/sync age,
   pending offline operations and age, WebSocket reconnect outcomes, explicit
   alarm scheduling failures, alarm-mutation failure monitoring, and push
   delivery latency.
2. Add durable metrics storage and dashboards from the structured events.
3. Add automated server/client log-redaction tests and define log
   retention/rotation/deletion for backend and local client logs.
4. Run alert checks against a production-style deployment and tune thresholds.
