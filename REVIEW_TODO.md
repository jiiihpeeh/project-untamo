# Review TODO — external code-review follow-up

Follow-up checklist for repository-level reviews of project-Untamo.
Added: 2026-12-24; updated with the latest "Project Untamo — Technical Review"
repository-level pass.

The reviews assessed repository structure, documentation, and available engineering
evidence. They did **not** clone or compile the project, run the test suites, or
perform a line-by-line security audit. Treat conclusions as priorities and
hypotheses to verify, not confirmed defects. This file owns review follow-up;
detailed feature and implementation tracking stays in the existing checklists.

## Review baseline

**Latest review:** "Project Untamo — Technical Review" (repository-level,
architecture/documentation/CI-based; it did not independently compile the
repository or audit every source file). The earlier repository-level baseline is
superseded and kept in git history.

**Verdict:** ambitious, technically interesting cross-platform application with
substantial engineering already implemented and a solid architecture worth
preserving. Production readiness still depends on completing verification work,
especially real-device Android alarm reliability, synchronization/reconnect
testing, database recovery validation, and release gates.

**Scores (subjective, latest review):**

| Area | Score |
| --- | --- |
| Overall engineering potential | 8.2 / 10 |
| Architecture | 9.2 / 10 |
| Technology choices | 9.0 / 10 |
| Feature completeness | 9.0 / 10 |
| Security groundwork | 8.0 / 10 |
| Testing infrastructure | 8.5 / 10 |
| Operational readiness | 7.0 / 10 |
| Verified reliability | 6.5 / 10 |

**Strengths to preserve:**

- Shared `untamo-core` domain, persistence, API, and sync layer across native and
  web.
- Offline-first behavior: persisted alarms, queued edits, reconnection,
  timezone/DST, and background synchronization.
- CBOR-first native transport with JSON fallback.
- Meaningful security hardening: constant-time token comparison, session
  revocation after password changes, WebSocket session validation, throttles,
  atomic QR login, CORS restrictions, endpoint allowlists, and ownership checks.
- Existing CI coverage, deployment documentation, push infrastructure, and
  extensive implementation history.

**Primary risk:** reliability is still assumed from implementation and
documentation rather than demonstrated through real-world testing. Pause major
feature work until alarm delivery, synchronization convergence, WebSocket
recovery, database recovery, and release gates have recorded evidence.

**Latest review priority map:**

| Latest review priority | Tracked under | Current status |
| --- | --- | --- |
| P0 Real Android alarm reliability testing | P0.1, P1.2 | Open — matrix defined, device execution pending |
| P0 FCM and Doze end-to-end testing | P1.2 | Open — real credentials/hardware required |
| P0 Concurrent synchronization tests | P0.2 | Partial — property/two-session tests exist; live multi-client WebSocket convergence pending |
| P1 Database recovery testing | P2.2 | Automated local backup/restore/migration/retention tests in CI; production/Turso drill pending |
| P1 WebSocket reconnection testing | P1.4 | Open — added below |
| P1 Physical Android device compatibility | P1.2 | Open |
| P2 Web/mobile visual polish | P2.3 | Open — detail in `CROSS_PLATFORM_TODO.md` / `EGUI_AND_ANDROID_TODO.md` |
| P2 Performance and battery profiling | P2.4 | Open — detail in `CROSS_PLATFORM_TODO.md` / `EGUI_AND_ANDROID_TODO.md` |
| P2 Accessibility testing on real devices | P2.5 | Open — detail in `EGUI_AND_ANDROID_TODO.md` |

The latest review's architectural recommendations map as follows:

- Alarm reliability contract — defined in
  [`docs/ALARM_DELIVERY_TEST_PLAN.md`](docs/ALARM_DELIVERY_TEST_PLAN.md).
- Formally testable synchronization — shared reconciliation and property tests
  exist; live multi-client end-to-end convergence still needs coverage.
- Stronger observability — partially implemented; remaining signals are in P1.3
  and P1.4.
- Platform-independent reliability suite — shared core DST/catch-up/due-window
  tests implemented.
- Release gates — template defined in the test plan, but not yet enforced or
  evidenced for an actual release.

**Related tracking documents:**

- [`TODO.md`](TODO.md) — prior security/correctness fixes and verification notes.
- [`docs/CROSS_PLATFORM_TODO.md`](docs/CROSS_PLATFORM_TODO.md) — cross-platform
  delivery, push, release, and verification work.
- [`docs/EGUI_AND_ANDROID_TODO.md`](docs/EGUI_AND_ANDROID_TODO.md) — desktop/Android
  implementation and remaining device checks.
- [`docs/LEPTOS_FRONTEND_TODO.md`](docs/LEPTOS_FRONTEND_TODO.md) and
  [`docs/CBOR_PLAN.md`](docs/CBOR_PLAN.md) — web and transport status.
- [`docs/ALARM_DELIVERY_TEST_PLAN.md`](docs/ALARM_DELIVERY_TEST_PLAN.md) —
  platform delivery guarantees, scenario matrix, and release evidence gate.
- [`docs/SYNC_CONTRACT.md`](docs/SYNC_CONTRACT.md) — conflict resolution,
  event ordering, retry semantics, and idempotency contract.
- [`docs/SECURITY_THREAT_MODEL.md`](docs/SECURITY_THREAT_MODEL.md) — assets,
  trust boundaries, controls, and residual security risks.
- [`docs/ANDROID_DEVICE_TEST_MATRIX.md`](docs/ANDROID_DEVICE_TEST_MATRIX.md) —
  physical-device, Doze, FCM, and OEM verification matrix.
- [`docs/OBSERVABILITY.md`](docs/OBSERVABILITY.md) — signal inventory,
  structured reliability event schema, and alert runbook.
- [`docs/DISASTER_RECOVERY_DRILL.md`](docs/DISASTER_RECOVERY_DRILL.md) — recorded
  backup/restore drill and recovery limitations.
- [`android/README.md`](android/README.md), [`web/README.md`](web/README.md), and
  [`deploy/README.md`](deploy/README.md) — platform and deployment notes.

## Working rules

- Check an item only when its acceptance evidence exists and is linked in this file.
- Separate **implemented**, **automated-tested**, and **manually/device-verified**.
  A passing build is not proof that background alarms work on a device.
- Behavior that cannot be guaranteed must be stated explicitly in user-facing docs
  (for example, browser alarms only ring while the tab/installed app is open, and
  Web Push provides synchronization rather than an independent alarm scheduler).
- Record commands, CI runs, device/OS versions, timestamps, and logs/results for
  verification work.

## P0 — Release blockers

### P0.1 Alarm-delivery test framework

Turn alarm delivery into a repeatable, release-blocking test discipline.

- [x] Define the supported delivery guarantee for each platform (Linux desktop,
  Android, web). Include limitations for explicit quit, process kill, reboot,
  browser closure, Doze, and permission denial. See
  [`docs/ALARM_DELIVERY_TEST_PLAN.md`](docs/ALARM_DELIVERY_TEST_PLAN.md).
- [x] Build a scenario matrix covering at least:
  - suspend/resume, reboot/autostart, explicit quit scheduler handoff, and process kill;
  - forward/backward clock jumps and timezone/DST changes (online and offline);
  - server unreachable/offline startup and recovery;
  - missed alarms and overdue firing;
  - duplicate notifications, repeated broadcast delivery, and stale actions;
  - an alarm edited, disabled, or deleted after it was scheduled;
  - Android Doze/battery restrictions and boot/package-replaced/time/timezone events;
  - audio/notification permission denial and notification-channel restrictions.
  Matrix with current coverage and known gaps is in
  [`docs/ALARM_DELIVERY_TEST_PLAN.md`](docs/ALARM_DELIVERY_TEST_PLAN.md).
- [x] Add the latest review's explicit matrix cases that are not yet called out:
  push disabled, network unavailable, server unavailable, and alarm modified on
  another device. Added as Android scenarios A12/A13 in
  [`docs/ANDROID_DEVICE_TEST_MATRIX.md`](docs/ANDROID_DEVICE_TEST_MATRIX.md)
  and [`docs/ALARM_DELIVERY_TEST_PLAN.md`](docs/ALARM_DELIVERY_TEST_PLAN.md);
  physical execution remains in P1.2.
- [ ] Automate scenarios that can run in CI, local harnesses, or emulators; add
  explicit manual scripts for behavior only observable on physical devices.
  In progress: shared DST/catch-up/due-window and stale-occurrence validation
  logic/tests landed in `core/src/domain/alarm_time.rs`, with native
  scheduler/watcher/bridge and web regressions. Remaining: broader cross-client
  and device harnesses.
- [ ] Make critical scenarios a release gate and store a pass/fail result for each
  release with build, platform, device/OS, timings, and log references.
  Gate template and Android matrix are defined, but the gate is not yet wired
  into a release sign-off path and release runs still need to be recorded.

**Acceptance:** every scenario has an expected result and named verification path;
critical scenarios pass on each supported platform, or the limitation is documented
and accepted.

**Related:** P0 alarm items and the definition of done in
`docs/CROSS_PLATFORM_TODO.md`; Android checks in `docs/EGUI_AND_ANDROID_TODO.md`.

### P0.2 Synchronization correctness

Define the sync contract before expanding tests further.

- [x] Document conflict resolution, authority/ownership, event ordering, retry and
  acknowledgement semantics, idempotency keys/deduplication, reconnect recovery, and
  what happens when server updates arrive while local edits are pending.
  See [`docs/SYNC_CONTRACT.md`](docs/SYNC_CONTRACT.md).
- [x] Specify behavior for:
  - two devices editing, toggling, or deleting the same alarm;
  - a stale device reconnecting after a long offline period;
  - duplicate or out-of-order REST/WebSocket/push events;
  - interrupted syncs and retries across app/process restarts;
  - timezone/DST changes accumulated while offline;
  - push wake-ups referring to an alarm that was already deleted.
  Conflict matrix is in [`docs/SYNC_CONTRACT.md`](docs/SYNC_CONTRACT.md).
- [x] Audit `core/` and `backend/` against that contract, including transaction
  boundaries and concurrent writes. Audited and fixed: shared reconciliation
  helpers, stale-response guards, atomic server monotonic `modified`, and
  idempotent offline creates with per-user client keys. Remaining limitations
  (no tombstones, offline delete unsupported, clock-skew effects) are explicit in
  [`docs/SYNC_CONTRACT.md`](docs/SYNC_CONTRACT.md).
- [x] Add property-based/model-based tests over sync event sequences and multi-client
  integration tests for offline, reconnect, duplicate, and reconnect-after-crash flows.
  Covered by property tests in `core/src/domain/sync.rs`, lost-response sync
  recovery in `core/src/sync_engine.rs`, and two-session monotonic update,
  idempotent replay, and delete-vs-late-edit tests in `backend/tests/untamo.rs`.
- [x] Add a failing-then-passing regression test for every defect found.
  Current fixes are covered by stale-event/idempotency tests, stale-response
  guard tests, monotonic backend update/replay tests, and offline-edit merge tests.
- [x] Add a live multi-client WebSocket convergence test with at least two
  authenticated clients: simultaneous edits, delete-vs-offline-edit conflict,
  duplicate/out-of-order events, reconnect after a long offline period, and
  confirmation that all clients converge on the server snapshot. Covered by
  `backend/tests/ws_sync.rs` including
  `live_out_of_order_and_duplicate_alarm_events_converge` (live events applied
  out of order/duplicated through the shared core sync guard), concurrent-edit
  convergence, delete/offline reconnect, single delivery after reconnect, and
  live server-restart/retry/reconnect.
- [x] Define and test device removal while that device has pending offline
  changes. Pending offline alarms now strip removed device ids; inserts with no
  remaining device are dropped and edits with no remaining device are discarded
  so server state wins, with `current_device` cleared and a privacy-safe
  `sync_conflict` event logged. Covered by
  `removed_devices_filter_or_drop_only_pending_offline_alarms` and
  `baseline_sync_reconciles_removed_device_pending_changes`, and documented in
  [`docs/SYNC_CONTRACT.md`](docs/SYNC_CONTRACT.md).
- [x] Define and test expired sessions during queued operations. Chosen behavior:
  a `401` clears the session/snapshot and explicitly discards pending offline
  changes (logged via `sync_session_expired` with the pending count), never
  replaying them under a later account. Covered by
  `sync_from_push_clears_session_on_unauthorized` and documented in
  [`docs/SYNC_CONTRACT.md`](docs/SYNC_CONTRACT.md).
- [x] Add long-offline reconnect coverage at the client boundary (pending queue
  age/contents, session expiry or refresh while offline, and convergence against
  the current server snapshot), coordinating with P1.4. Covered by
  `baseline_sync_converges_after_long_offline_period` (stale edits, server
  deletes, pending inserts, device rename, convergence),
  `PersistedState.last_sync_ms`/sync `pending_offline`/age fields, and native
  session-refresh tests (`offline_refresh_failure_preserves_cached_session_and_pending_changes`,
  `unauthorized_refresh_clears_cached_session`) plus expired-session sync tests.

**Acceptance:** the written contract matches the implementation; sequence/property
tests and live multi-client tests demonstrate convergence and idempotency;
removed-device and expired-session queue behavior is explicit and tested; known
conflict outcomes are explicit.

## P1 — Required before production

### P1.1 Security audit and threat model

The presence of Argon2id, session auth, P-256 cryptography, and encrypted Android
storage is a good start, not a security review.

- [x] Write a threat model covering assets, trust boundaries, sessions, device
  ownership, WebSockets, push authentication, administrator/owner access, stored
  credentials, backups, and logs. See
  [`docs/SECURITY_THREAT_MODEL.md`](docs/SECURITY_THREAT_MODEL.md).
- [ ] Audit and add negative tests for:
  - session expiration, revocation, token rotation, and logout cleanup;
  - WebSocket authentication/authorization and reconnect/replay behavior;
  - device ownership enforcement on every API/REST/WebSocket operation;
  - rate limiting and abuse controls for login, registration, activation, password
    reset, QR login, push routes, and WebSocket connections;
  - CSRF protection and browser session/cookie handling (if cookies are used);
  - authorization boundaries for administrator and owner endpoints;
  - push subscription validation, endpoint allowlisting, and registration abuse;
  - secrets, tokens, credentials, and personal data in logs, errors, and metrics;
  - Android Keystore encryption, migration, and the plaintext fallback when
    encryption is unavailable.
  In progress: session expiry/rotation/logout, cross-user ownership, QR-log
  redaction, admin-login throttling, WebSocket session revalidation, and
  constant-time push bridge secret checks are covered. Negative authorization
  tests now cover `/api/is-session-valid`, non-admin sessions with valid admin
  tokens, non-owner admins on owner routes and owner account PUT/DELETE, admin
  token rejection after demotion, QR expiry/deleted/inactive users, and expired
  sessions on activation endpoints. Rate-limit hardenings:
  auth/activation/reset/QR/push-bridge routes now use distinct throttle buckets,
  and negative tests assert 429 enforcement for login, registration, password
  reset, activation, resend activation, QR login, and push bridge registration.
  Rate-limit storage was reviewed: the framework defaults to process-local
  memory; the reference deployment is single-instance, and horizontal scaling
  requires configuring a shared cache/database store. Physical-device Keystore
  fallback validation remains.
- [x] Track findings with severity and owner; fix or explicitly accept residual risk.
  Residual risks are tracked in
  [`docs/SECURITY_THREAT_MODEL.md`](docs/SECURITY_THREAT_MODEL.md).
- [x] Re-test fixes and record the reviewed commit/version.
  Backend suite (26 `untamo`, 9 push, 4 CBOR, 3 compression, 24 unit tests, plus
  edit-user rate-limit coverage) and clippy pass; re-test physical-device
  Keystore path during Android validation.

**Acceptance:** threat model reviewed; no unresolved high/critical findings; authz
and abuse controls covered by automated negative tests. `TODO.md` records earlier
fixes in several of these areas — verify them independently and look for bypasses
and uncovered paths.

### P1.2 Android physical-device matrix

An APK that builds in CI is not evidence that background alarms work on real devices.

- [x] Define a repeatable device matrix: Pixel and Samsung devices plus at least one
  device with aggressive OEM battery management, across supported API levels and
  clean-install/upgrade paths. See
  [`docs/ANDROID_DEVICE_TEST_MATRIX.md`](docs/ANDROID_DEVICE_TEST_MATRIX.md).
- [ ] Run real FCM/autopush end-to-end tests with real project credentials while the
  app is foregrounded, backgrounded, killed, and in Doze.
- [ ] Verify locally scheduled alarms fire with push disabled, with network
  unavailable, and with the server unreachable; separately modify an alarm on
  another device while the target device is offline/backgrounded and confirm
  rescheduling and stale-intent rejection.
- [ ] Verify 15-minute WorkManager baseline sync, exact `AlarmManager` firing, boot and
  time/timezone/DST rescheduling, offline queue flush, notification actions
  (snooze/stop), audio playback, and push-triggered snapshot rescheduling.
- [ ] Resolve or explicitly document the headless emulator wgpu/SwiftShader crash
  noted in `docs/EGUI_AND_ANDROID_TODO.md` so E1 emulator validation is
  repeatable, and re-verify baseline WorkManager sync on the emulator.
- [ ] Measure background/Doze delivery latency against the product requirement and
  document required battery-optimization guidance.
- [ ] Record device model, OS/API level, build, steps, latency, result, and
  reproduction details for failures.
- [ ] Operationalize a dedicated physical-device release-validation process for
  release candidates: required device slots, scenario results, attached redacted
  evidence, and explicit sign-off that blocks release.

**Acceptance:** the matrix passes on physical hardware, or failures/limitations have
user-facing documentation and an accepted mitigation.

### P1.3 Observability

Make reliability failures measurable instead of relying on manual smoke tests.

- [x] Inventory existing signals (backend metrics/logs, `/admin/push-status`,
  scheduler logs, client diagnostics) and identify blind spots. See
  [`docs/OBSERVABILITY.md`](docs/OBSERVABILITY.md).
- [x] Define and add structured metrics/events for alarm scheduled, rescheduled,
  fired, firing latency, late/missed alarms, wake source, alarm scheduling
  failures, sync attempt/failure/retry, last successful sync/sync age, pending
  offline operations, conflict/duplicate handling, recovery, WebSocket reconnect
  outcomes, and push delivery latency. Implemented across backend aggregate
  counters, `/admin/reliability-status`, `/admin/push-status` delivery latency,
  persisted `last_sync_ms`, core/desktop/Android structured events, and
  alarm-mutation failure counters; see
  [`docs/OBSERVABILITY.md`](docs/OBSERVABILITY.md).
- [x] Keep local/client diagnostics distinguishable from backend-visible events and
  define how (or whether) offline clients report them. Policy documented and
  implemented as local-only events/counters; aggregate server metrics remain
  separate and opt-in upload/export remains future.
- [ ] Add dashboards, alert thresholds, and a response runbook for missed/late alarms,
  sync failure spikes, and push delivery failures. Draft runbook and executable
  threshold checker (`deploy/check-health.py` + unit tests/CI) added, plus a
  privacy-safe durable JSONL snapshot collector (`deploy/collect-metrics.py` +
  tests); external dashboard/metrics-pipeline configuration and a
  production-deployment alert/collector run remain.
- [x] Exclude alarm contents, tokens, and personal data; verify redaction.
  Aggregate endpoint redaction is tested; core tracing-log capture tests cover
  sync/expiry/WebSocket events, and `backend/tests/log_redaction.rs` covers
  credential/session/QR-log redaction.
- [x] Define and implement log retention/rotation and deletion for backend,
  deployment, and local client logs, including sensitive-data audit and redaction
  requirements for retained support logs. Desktop logs rotate at 5 MiB (one
  `.1` file); deployment guidance covers journald/Docker retention, Android/web
  OS-managed logs, and support-export redaction; see
  [`docs/OBSERVABILITY.md`](docs/OBSERVABILITY.md).

**Acceptance:** metrics are visible in a test deployment, alerts are tested, the
runbook is documented, and privacy review is complete.

### P1.4 WebSocket lifecycle and reconnect verification

The latest review calls out reconnect/lifecycle paths that can silently leave
clients displaying different alarm states.

- [x] Add automated reconnect tests covering:
  - [x] reconnect with an expired or revoked session (rejected, client notified
    and does not loop), and token rotation during an active connection (old
    socket closed, client reconnects with the rotated token). Covered by
    `expired_and_revoked_sessions_cannot_reconnect`,
    `token_rotation_closes_active_socket_and_rejects_old_token`, and
    `action_socket_loop_stops_after_unauthorized_handshake`; native clients now
    invalidate the session on `ActionEvent::Unauthorized`.
  - [x] server restart during synchronization (clients reconnect, fetch
    `/api/update`, preserve/retry pending offline edits without duplicates).
    `baseline_sync_retries_after_connection_drop_during_update` covers dropped
    connection mid-sync retry; `live_server_restart_preserves_state_and_allows_reconnect`
    covers real HTTP/WebSocket restart, failed-edit retry, idempotent create
    replay, and reconnect to the restarted server.
  - [x] slow-client queue overflow/disconnect and subsequent recovery (reconnect
    replaces the dropped connection and delivers later broadcasts):
    `slow_connections_are_dropped_and_can_recover_after_reconnect`; client-side
    full snapshot refresh after reconnect is covered by the core sync/live
    reconnect tests.
  - [x] duplicate event prevention after reconnect (idempotent apply + snapshot)
    in a live test: `offline_client_reconnects_after_delete_and_converges`
    asserts one delivery after reconnect; core property/idempotency tests cover
    duplicate/out-of-order event application.
- [ ] Verify network switching (Wi-Fi ↔ mobile) and intermittent connectivity
  recovery on desktop/Android/browser where applicable, recording evidence.
- [x] Confirm and extend negative tests around hub cleanup, reconnect replacing
  an old connection, session revalidation, and bounded slow-client queues in
  `backend/src/services/ws_hub.rs` and route tests. Old-socket close and
  slow-client recovery are covered; periodic session revalidation closure is
  covered by `periodic_session_revalidation_closes_revoked_connection` (which
  also verified upgraded WebSocket tasks preserve Laravel request context for
  DB-backed revalidation); client transient reconnect/backoff is covered by
  `action_socket_loop_retries_transient_failure_and_reconnects`.
- [x] Emit/log reconnect attempt/outcome and closure-reason metrics without
  tokens or payloads (cross-references P1.3). Core logs `ws_connect_attempt`,
  `ws_connect_result`, and `ws_disconnected`; backend counts `wsReconnects`,
  `wsClientClosed`, `wsSlowDisconnects`, `wsServerClosed`, and
  `wsSessionClosed`.

**Acceptance:** reconnect/lifecycle scenarios have automated coverage or
recorded manual evidence, clients always reconcile to `/api/update` after a
gap/restart, duplicate events are harmless, and slow/disconnected clients cannot
leave stale state silently.

## P2 — Consolidation and maintenance

### P2.1 Single release-readiness checklist

The review found detailed but fragmented status across multiple TODO documents.

- [x] Consolidate implementation TODOs into one release-readiness entry point or make
  one document authoritative and link the rest. Created
  [`docs/RELEASE_READINESS.md`](docs/RELEASE_READINESS.md) as the authoritative
  release-status entry point.
- [x] For every capability, show separate states: implemented, automated-tested,
  manually/device-verified, known limitation, with links to evidence.
- [x] Remove or archive stale claims and duplicate checklists; update `README.md` and
  `docs/README.md` to the new source of truth. Existing checklists are marked as
  implementation detail/history and are not release claims.
- [x] Keep implementation history separate from the verified release checklist.

**Acceptance:** one place answers "what works, how was it verified, and what remains?"
without contradictory claims.

### P2.2 Disaster-recovery rehearsal

- [x] Document the complete backup scope: libSQL database, settings storage/secrets,
  push credentials (VAPID/FCM), server config, and version/schema information.
  Documented in `deploy/README.md` and
  [`docs/DISASTER_RECOVERY_DRILL.md`](docs/DISASTER_RECOVERY_DRILL.md).
- [x] Write a restore procedure for local libSQL deployment and any supported hosted
  Turso deployment, including permissions, migration compatibility, and secret
  rotation/restoration. Added `deploy/restore.sh` and updated `deploy/README.md`.
- [x] Restore a real backup to a clean test environment and verify expected session
  behavior, login, users, device ownership, alarms, timers, settings, and push
  subscriptions, then confirm clients resynchronize. Local drill completed; see
  [`docs/DISASTER_RECOVERY_DRILL.md`](docs/DISASTER_RECOVERY_DRILL.md). (Client
  resync is covered by `/api/update` snapshot verification; real Turso and live
  push delivery remain environment-specific follow-ups.)
- [x] Record actual recovery time/point objectives, failed steps, and rollback.
  Local drill recorded ~0.06 s restore + ~0.21 s startup; no failed steps; rollback
  snapshots and RPO/RTO limitations documented.
- [x] Add an automated backup-and-restore integration test (SQLite backup +
  settings, integrity check, pre-restore snapshot/rollback, startup with restored
  data, sessions/login/relationships/new write) to CI; the local drill is recorded
  but is not an automated regression test. Added
  `deploy/test_backup_restore.py` covering scripts/assets and CI execution; full
  backend-binary startup/login against the restored DB remains covered by the
  recorded local drill and production drill.
- [x] Test and document database migration failure/recovery: a failed forward
  migration, restoring the matching pre-upgrade backup/prior binary, then rolling
  forward again, including expected data loss and exact operator steps.
  `deploy/test_backup_restore.py` exercises pre-upgrade backup restore,
  pre-restore snapshot preservation, and re-applying the `alarms.ClientKey`
  migration; steps are in `deploy/README.md`.
- [x] Provide and verify scheduled backup automation (cron/systemd timer/container
  job), retention, encryption, offsite copy, and periodic restore verification;
  remote Turso point-in-time restore remains part of the production drill.
  Added `deploy/scheduled-backup.sh`, `deploy/prune-backups.sh`,
  `deploy/untamo-backup.service`/`.timer`, Docker image script/sqlite packaging,
  and hook-path/retention tests. Actual production offsite/encryption transport
  and remote Turso PITR still need environment execution.

**Acceptance:** at least one restore drill is executed from backup to a working
environment with recorded evidence and documented limitations; automated
backup/restore and migration-recovery checks pass in CI; production/Turso/live
push recovery is documented and exercised when the environment is available.

### P2.3 Web/mobile visual polish

The latest review rates visual polish as P2, and detailed remaining UI items
already exist in the historical checklists.

- [ ] Complete a final visual/interaction review of web, Android, and desktop
  alarm, timer, settings, modal, loading/error/empty, dark/light, responsive,
  and alarm-ringing screens; record screenshots/findings and fix or track them.
- [ ] Sign off the mobile/touch web layout and reference-screenshot comparisons
  tracked in `docs/CROSS_PLATFORM_TODO.md`; verify Android rotation/theme
  recreation on device/emulator.

### P2.4 Performance and battery profiling

- [ ] Baseline startup time, memory/texture leaks, APK size, alarm-list load,
  and sync payload/transfer on representative builds.
- [ ] Measure Android background wake-ups (WorkManager cadence, FCM, exact
  alarms) and battery/network impact; measure desktop scheduler idle CPU and
  wake cadence; document results and fix regressions.
- [ ] Record accepted baselines or regression thresholds.

### P2.5 Accessibility testing on real devices

Automated accessibility groundwork exists; the latest review calls for manual
device verification.

- [ ] Run browser keyboard/focus, screen-reader, zoom/large-text, contrast, and
  reduced-motion checks on web flows.
- [ ] Run TalkBack, large-font, and keyboard/D-pad checks on Android flows
  including alarm ringing/actions.
- [ ] Run desktop keyboard/focus and available screen-reader checks (for example
  Orca) on alarm, timer, settings, and modal flows; record results and fix
  blockers.

## Deeper source-review backlog

Both review passes were repository-level; the latest review explicitly notes it
did not compile the repository or audit every source file and recommends a
file-by-file pass starting with `core/` and `backend/`. The internal source-review
pass below was completed in the prior work and linked to evidence; it must still
be independently re-verified against the release commit (see Definition of done).

### 1. `core/`

- [x] Review alarm-time calculation: weekly rules, DST gaps/overlaps, timezone
  changes, clock jumps, snooze, and overdue/missed alarms.
- [x] Review sync/offline queues: durability, ordering, retries, conflict resolution,
  idempotency, duplicate suppression, and crash recovery.
- [x] Review persistence: schema/migration, atomic writes, corruption handling,
  partial-write recovery, and sensitive-data storage. Hardened with unique atomic
  temp files, writer lock file, previous-state backup recovery, parent-directory
  fsync, and tests for concurrent saves/corrupt-primary recovery (`core/src/state/storage.rs`).

### 2. `backend/`

- [x] Review authentication, session lifecycle, token rotation/revocation, CSRF/CORS,
  and rate limiting. Verified Argon2id, session expiry/active checks, refresh
  rotation, logout/reset revocation, explicit CORS without credentials, token
  header auth (no cookie CSRF surface), per-route throttles, and admin-login
  throttle; negative tests cover expiry/rotation/logout and admin auth boundaries.
- [x] Review authorization and ownership checks on every route and WebSocket event.
  Handlers filter by session user and update/delete return 404 when no owned row
  matches; tests cover cross-user alarm/device/timer/color isolation and
  admin/owner authorization boundaries.
- [x] Review database queries/transactions for races, missing ownership filters,
  stale reads, and migration safety. Reviewed registration/reset/QR atomicity,
  alarm monotonic updates and idempotent create, device name uniqueness
  transactions, and migration ordering; concurrency/idempotency tests added.
- [x] Review WebSocket hub lifecycle, event ordering/broadcast semantics, slow-client
  handling, and reconnect cleanup. Existing hub tests cover origin exclusion,
  unpaired clients, reconnect cleanup, and bounded slow-client queues; session
  expiry revalidation added.
- [x] Review push endpoints/bridge for validation, abuse prevention, secret handling,
  and delivery metrics. HTTPS endpoint allowlists, UUID/token validation, bridge
  caps/throttles, constant-time secret comparison, redacted status, and push
  metrics/tests reviewed.

### 3. `android/`

- [x] Review `AlarmManager`, boot/time/timezone reschedule, `WorkManager`, FCM
  handling, and notification/action edge cases. Reviewed catch-up/stale intent
  validation, boot/time/package receivers, baseline/push workers, notification
  actions, and alarm fired-occurrence guards; physical verification remains in
  P1.1/P1.2 device matrices.
- [x] Review process lifecycle, foreground-service limits, Doze behavior, audio focus,
  and permission flows. Code paths reviewed and documented; Doze/OEM/audio and
  permission behavior requires physical-device execution.
- [x] Review Keystore-backed state encryption, fallback behavior, and credential
  cleanup on logout. AES-GCM Keystore codec, state token field coverage, and
  plaintext fallback are reviewed and tracked as residual risk; physical-device
  fallback validation remains open.

### 4. `native-gui/`

- [x] Review scheduler correctness, autostart/tray/quit handoff, suspend/resume and
  clock/timezone handling, and single-instance locking. Reviewed shared core
  scheduling, scheduler tick tests, GUI/scheduler lock handling, and timezone
  tests; manual desktop evidence remains in P0.1 matrix.
- [x] Review persisted-snapshot loading and alarm firing without a reachable server.
  Covered by offline persisted-alarm and cached-session tests.

### 5. `web/`

- [x] Review service-worker caching/update behavior, Web Push wake-up handling, and
  stale-cache risks. Fixed sign-out/401 cleanup to remove both cached auth and
  cached `/api/update` payloads; fetch handlers exclude authenticated/API paths.
- [x] Review browser alarm behavior, visibility/focus/online refresh logic, CBOR/JSON
  fallback, and logout cleanup of local/IndexedDB data. Reviewed catch-up/rung
  history, refresh triggers, transport fallback, and audio/session cleanup; browser
  execution evidence remains in P0.1 matrix.

## Definition of done

- [ ] All P0 items complete with linked automated and device-run evidence.
- [ ] P1 items complete: security findings resolved/accepted, Android matrix
  passed or explicitly limited in user docs, observability signals/alerts
  active, and WebSocket reconnect/lifecycle behavior verified.
- [ ] Release gates for alarm delivery, Android physical validation, database
  backup/restore/migration recovery, and observability are enforced for a
  release candidate with stored evidence.
- [ ] Documentation consolidated with verified behavior separated from claims;
  DR rehearsal and automated backup/restore tests completed.
- [ ] Latest review P2 items (visual polish, performance/battery profiling,
  real-device accessibility) completed or explicitly accepted with evidence.
- [ ] Deeper source review re-verified for all five areas against the release
  commit, with findings fixed or tracked.
- [ ] Re-review based on an actual build, executed tests, and source audit updates the
  scores and production-readiness verdict.
