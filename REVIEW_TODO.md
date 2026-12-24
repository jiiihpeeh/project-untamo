# Review TODO — external code-review follow-up

Follow-up checklist for the provided repository-level code review of project-Untamo.
Added: 2026-12-24.

The review assessed repository structure, documentation, and available engineering
evidence. It did **not** clone or compile the project, run the test suites, or
perform a line-by-line security audit. Treat its conclusions as priorities and
hypotheses to verify, not confirmed defects. This file owns the review follow-up;
detailed feature and implementation tracking stays in the existing checklists.

## Review baseline

**Verdict:** promising, technically ambitious advanced personal project; not yet a
verified production-grade alarm service.

**Scores (subjective, from the review):**

| Area | Score |
| --- | --- |
| Overall | 8.0 / 10 |
| Architecture | 9.0 / 10 |
| Code organization | 8.5 / 10 |
| Cross-platform design | 9.0 / 10 |
| Build automation | 8.5 / 10 |
| Testing infrastructure | 8.0 / 10 |
| Documentation | 8.0 / 10 |
| Production readiness | 6.5 / 10 |
| Verified operational reliability | 5.5 / 10 |

**Strengths to preserve:**

- Shared `untamo-core` domain, persistence, API, and sync layer across native and web.
- Offline-first behavior: persisted alarms, queued edits, reconnection, timezone/DST,
  and background synchronization.
- CBOR-first native transport with JSON fallback.
- Desktop reliability work: scheduler process, tray/autostart, suspend/resume, and
  persisted-snapshot alarm firing.

**Primary risk:** proving alarm delivery across very different platform lifecycles
and power-management regimes is harder than implementing the UI. Adding major
features should pause until alarm reliability, synchronization correctness, and
security are demonstrated with evidence.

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
- [ ] Automate scenarios that can run in CI, local harnesses, or emulators; add
  explicit manual scripts for behavior only observable on physical devices.
  In progress: shared DST/catch-up/due-window and stale-occurrence validation
  logic/tests landed in `core/src/domain/alarm_time.rs`, with native
  scheduler/watcher/bridge and web regressions. Remaining: broader cross-client
  and device harnesses.
- [ ] Make critical scenarios a release gate and store a pass/fail result for each
  release with build, platform, device/OS, timings, and log references.
  Gate template is defined in `docs/ALARM_DELIVERY_TEST_PLAN.md`; release runs
  still need to be recorded.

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

**Acceptance:** the written contract matches the implementation; sequence/property
tests demonstrate convergence and idempotency; known conflict outcomes are explicit.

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
  constant-time push bridge secret checks are covered. Rate-limit storage was
  reviewed: the framework defaults to process-local memory; the reference
  deployment is single-instance, and horizontal scaling requires configuring a
  shared cache/database store. Physical-device Keystore fallback validation
  remains.
- [x] Track findings with severity and owner; fix or explicitly accept residual risk.
  Residual risks are tracked in
  [`docs/SECURITY_THREAT_MODEL.md`](docs/SECURITY_THREAT_MODEL.md).
- [x] Re-test fixes and record the reviewed commit/version.
  Backend suite (18 `untamo`, 9 push, 4 CBOR, 3 compression, 21 unit tests) and
  clippy pass; re-test physical-device Keystore path during Android validation.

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
- [ ] Verify 15-minute WorkManager baseline sync, exact `AlarmManager` firing, boot and
  time/timezone rescheduling, offline queue flush, notification actions
  (snooze/stop), audio playback, and push-triggered snapshot rescheduling.
- [ ] Measure background/Doze delivery latency against the product requirement and
  document required battery-optimization guidance.
- [ ] Record device model, OS/API level, build, steps, latency, result, and
  reproduction details for failures.

**Acceptance:** the matrix passes on physical hardware, or failures/limitations have
user-facing documentation and an accepted mitigation.

### P1.3 Observability

Make reliability failures measurable instead of relying on manual smoke tests.

- [x] Inventory existing signals (backend metrics/logs, `/admin/push-status`,
  scheduler logs, client diagnostics) and identify blind spots. See
  [`docs/OBSERVABILITY.md`](docs/OBSERVABILITY.md).
- [ ] Define and add structured metrics/events for alarm scheduled, rescheduled,
  fired, firing latency, late/missed alarms, wake source, sync attempt/failure/retry,
  sync age, conflict/duplicate handling, and recovery. In progress: backend
  aggregate counters plus desktop/Android `untamo_reliability` structured events
  and conflict/merge outcomes added; sync-age event coverage remains.
- [ ] Keep local/client diagnostics distinguishable from backend-visible events and
  define how (or whether) offline clients report them. Policy documented and
  implemented as local-only events/counters; opt-in upload/export remains future.
- [ ] Add dashboards, alert thresholds, and a response runbook for missed/late alarms,
  sync failure spikes, and push delivery failures. Draft runbook and executable
  threshold checker (`deploy/check-health.py` + unit tests/CI) added; dashboards
  and durable metrics remain.
- [ ] Exclude alarm contents, tokens, and personal data; verify redaction.
  Aggregate endpoint redaction is tested; client event fields are privacy-safe by
  construction, with automated log-redaction tests still to add.

**Acceptance:** metrics are visible in a test deployment, alerts are tested, the
runbook is documented, and privacy review is complete.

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

**Acceptance:** at least one restore drill is executed from backup to a working
environment with recorded evidence and documented limitations.

## Deeper source-review backlog

The review was repository-level. Perform a line-by-line review, starting with
`core/` and `backend/` because they determine correctness and security for all clients.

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
- [ ] P1 security findings resolved/accepted; threat model approved; Android matrix
  passed or explicitly limited in user docs.
- [ ] Observability alerts and runbook active.
- [ ] Documentation consolidated with verified behavior separated from claims; DR
  rehearsal completed.
- [ ] Deeper source review completed for all five areas, with findings fixed or
  tracked.
- [ ] Re-review based on an actual build, executed tests, and source audit updates the
  scores and production-readiness verdict.
