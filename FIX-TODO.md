# Fix TODO — code-review follow-up

Created: 2026-12-24  
Review baseline: `fc8f88d` (`Rename pairing server override to UNTAMO_SERVER_URL`)

This file tracks concrete defects found during the project source review. It is
separate from [`REVIEW_TODO.md`](REVIEW_TODO.md), which remains the external-review
readiness checklist, and [`docs/RELEASE_READINESS.md`](docs/RELEASE_READINESS.md),
which remains the authoritative release-status entry point.

Rules:

- Check an item only when the fix and its regression test/verification evidence
  are committed or linked in this file.
- Keep security findings and data-loss/reliability fixes ahead of feature work.
- Record new test names and any manual verification details with each checked
  item.

## Review baseline verification (2026-12-24)

- `core`: `cargo test --offline` — 79 unit + 8 transport tests passed; 1 live-backend test ignored by design.
- `backend`: `cargo test --offline` — 21 unit + 4 CBOR + 3 compression + 1 log-redaction + 9 push + 20 `untamo` + 7 `ws_sync` tests passed.
- `native-gui`: `cargo test --offline --lib` — 135 tests passed.
- `web`: WASM tests under headless Firefox — 5 passed.
- `deploy`: `python3 -m unittest discover -s deploy -p 'test_*.py'` — 10 passed.
- Clippy: clean for `core`, `backend`, and `native-gui`.
- Formatting: **`cargo fmt --all -- --check` fails in `web/` and `native-gui/`**.
- CI: **red on recent pushes** — `web`/`native` fail formatting; `android` fails in
  `android-actions/setup-android@v3` during SDK license acceptance before building.
  `backend`, `core`, and `deploy-config` pass.

---

## P0 — Security, data loss, and release blockers

### 1. Isolate credentials across QR login and server changes

- [ ] Core: do not attach `token`/`admintoken` to unauthenticated endpoints
  (`/login`, `/register`, `/qr-login`, `/forgot-password`, `/reset-password`,
  `/resend-activation`, activation endpoints, etc.).
- [ ] Core: clear credentials when `set_base()` changes origin, and strip custom
  auth headers on cross-origin redirects or disable cross-origin redirects.
- [ ] Web: validate QR-supplied server URLs (`http`/`https`), authenticate against
  a temporary client, and only persist/apply the address after successful QR
  login. Do not update push-auth cache with the old token for the new server.
- [ ] Native: authenticate against the candidate server first; apply and persist
  the new address only on success (roll back or leave the old address on error).
- [ ] Regression tests: a QR payload pointing at another origin never receives the
  existing session/admin token; failed QR login leaves the old server unchanged.

Relevant code: `core/src/api/client.rs`, `web/src/state.rs`, `web/src/modals.rs`,
`native-gui/src/ui/qr.rs`, `native-gui/src/app.rs`.

### 2. Enforce session/account isolation across async responses and cached state

- [ ] Web: clear cached alarms/devices/timers/audio and pending offline queue before
  applying a new login or QR login; prevent one account’s offline queue from being
  flushed under another account.
- [ ] Native: stamp `SessionChecked`, `Updated`, `Refresh`, `QrLogin`, and other
  auth-sensitive async results with a session generation/token and ignore stale
  responses after logout/login/invalidation.
- [ ] Sync/push: include the token used for background sync in `PushSyncEvent`;
  only invalidate the UI session when that token matches the current persisted
  token. Return a distinct “session changed/retry” result when
  `clear_session_for_sync` sees a newer token instead of returning `Unauthorized`.
- [ ] Regression tests: logout/login while session validation, `/api/update`,
  refresh-token, and QR login are in flight; old push-sync `Unauthorized` after
  re-authentication; cached offline alarms + login as another user.

Relevant code: `web/src/state.rs`, `native-gui/src/app.rs`,
`native-gui/src/push_bridge.rs`, `core/src/sync_engine.rs`.

### 3. Revoke admin elevation and clear all client privilege state

- [ ] Backend: delete the user’s `Admin` row on logout, password change/reset,
  admin demotion, deactivation, and user deletion.
- [ ] Native/web: clear API bearer/admin tokens, admin UI state, owner settings,
  web-push state, audio lists/editors, and other per-user fields centrally on
  logout, invalidation, and new login.
- [ ] Regression tests: an old admin token is rejected after logout/password reset/
  demotion even with a fresh session; client state is fully cleared in both logout
  paths.

Relevant code: `backend/src/http/auth.rs`, `backend/src/http/handlers/auth.rs`,
`backend/src/http/handlers/users.rs`, `backend/src/http/handlers/admin.rs`,
`native-gui/src/app.rs`, `web/src/state.rs`.

### 4. Configure trusted proxies for reverse-proxy deployments

- [ ] Add environment-configurable trusted proxy networks (e.g.
  `UNTAMO_TRUSTED_PROXIES`; documented loopback setup for Caddy/nginx, no
  unconditional `*`).
- [ ] Ensure per-IP throttles and `request.origin()` work with
  `X-Forwarded-For`/`Host`/`Proto` behind Caddy and nginx.
- [ ] Update `.env.example`, `deploy/README.md`, and deployment examples.
- [ ] Tests: distinct clients get distinct login/WebSocket throttle buckets behind a
  trusted proxy; untrusted peers cannot spoof forwarded headers; forwarded
  host/proto/scheme rewrite works.

Relevant code: `backend/src/app.rs`, `backend/src/routes/untamo.rs`,
`backend/src/http/handlers/sockets.rs`, `deploy/Caddyfile`, `deploy/README.md`.

### 5. Stop scheduled cleanup from deleting shared alarms

- [ ] Fix `remove_alarms_with_no_devices` so it only deletes alarms with no surviving
  devices, or filters missing device IDs instead of deleting on any missing ID.
- [ ] Broadcast alarms removed by cleanup (or align behavior explicitly with
  `docs/SYNC_CONTRACT.md`).
- [ ] Tests: multi-device alarm survives one device deletion; alarm with no devices
  is handled as intended; cleanup task startup scheduling is covered.

Relevant code: `backend/src/tasks.rs`, `docs/SYNC_CONTRACT.md`.

### 6. Fix service-worker caching and privacy behavior

- [ ] `activate` must delete only old shell caches, preserving the runtime cache
  holding push auth/update data; re-post auth on `controllerchange`/activation if
  needed.
- [ ] Cache only known public static assets; explicitly exclude `/admin/*` (and
  any authenticated endpoints) and purge sensitive entries on sign-out.
- [ ] Cache navigation responses only when `response.ok` and HTML content type;
  tie cache writes to `event.waitUntil`; never overwrite a good shell with errors.
- [ ] Tests/manual checks: service-worker version update preserves push auth;
  401/404/JSON navigation cannot poison `/index.html`; admin responses are absent
  offline and after logout.

Relevant code: `web/assets/sw.js`, `web/src/lib.rs`, `web/src/state.rs`.

### 7. Make web offline alarms actually ring

- [ ] Stop excluding `OFFLINE` alarm IDs from the tick scheduler and alarm popup;
  schedule all active alarms on the current device regardless of pending suffix.
- [ ] Persist turn-off/snooze/toggle changes for offline IDs locally so reload does
  not lose them.
- [ ] Prefetch/cache tunes for active alarms while online, and provide a visible
  error/local fallback when audio is unavailable offline.
- [ ] Tests: offline-created alarm fires while offline, turn-off persists, cached
  audio exists for active alarms without prior preview.

Relevant code: `web/src/state.rs`, `web/src/lib.rs`.

### 8. Fix WebSocket socket replacement and reconnect races

- [ ] Give each Action WebSocket a generation/identity; `on_close`/`on_error`/
  `on_open` must affect global state only when they still own the active socket.
- [ ] Cancel pending reconnect timers on connect/disconnect and detach handlers
  before closing replaced sockets.
- [ ] Regression test/mocked browser test: token refresh/force update produces one
  socket and no repeating reconnect loop; old close does not clear the new slot.

Relevant code: `web/src/state.rs`.

### 9. Enforce native desktop single-instance and quit handoff

- [ ] If `acquire_gui_lock()` returns `None`, focus/signal the existing instance or
  exit with a clear message instead of starting a second GUI.
- [ ] On any non-hidden exit with a persisted session, drop the GUI lock and spawn
  the detached scheduler, including when no tray is available.
- [ ] Tests: lock contention prevents duplicate instance; close without tray hands
  off to background scheduler.

Relevant code: `native-gui/src/app.rs`, `native-gui/src/scheduler.rs`.

### 10. Fix Android alarm/reminder delivery paths

- [ ] Apply/persist Snooze/Stop notification actions immediately even when the UI
  process is paused/backgrounded; only delegate to the UI when it is actually
  resumed/foregrounded, and reschedule `AlarmManager` before any network sync.
- [ ] Preserve overlapping/coincident overdue alarms when one alarm fires: resync
  in catch-up mode while excluding only the fired `(alarmId, dueAt)` occurrence.
- [ ] Handle DST/offset transitions: reschedule on transitions and every sync
  outcome, and validate occurrences using stored metadata/local date rather than
  recomputing wall time under the new offset alone.
- [ ] Remove blocking network I/O from `BroadcastReceiver.onReceive`; complete
  timers/actions and post notifications locally first, then enqueue WorkManager
  sync. Add retry/reschedule tests for slow/offline servers.
- [ ] Deliver missed countdown reminders after reboot/time change (handle overdue
  timers headlessly before scheduling future reminders).
- [ ] Tests: simultaneous/delayed due alarms, DST forward/backward, paused/killed
  process action handling, offline reminder completion, reboot with overdue timer.

Relevant code: `native-gui/src/platform.rs`, `native-gui/src/app.rs`,
`native-gui/src/alarm_bridge.rs`, `native-gui/src/push_bridge.rs`,
`core/src/domain/alarm_time.rs`, `core/src/sync_engine.rs`,
`android/app/src/main/kotlin/com/untamo/app/AlarmScheduler.kt`,
`android/app/src/main/kotlin/com/untamo/app/ReminderScheduler.kt`,
`android/app/src/main/kotlin/com/untamo/app/AlarmRescheduleReceiver.kt`.

### 11. Fix deployment artifacts and backup/restore scripts

- [ ] `scheduled-backup.sh`: propagate `backup.sh` failure before pruning or running
  the hook; do not mask failure through a pipe. Add failing-backup tests.
- [ ] `restore.sh`: while service is stopped, remove/checkpoint `-wal`, `-shm`, and
  `-journal` sidecars (and include them in pre-restore preservation as needed) so
  stale WAL cannot undo a restore. Add a stale-WAL regression test.
- [ ] `Dockerfile`: copy `core/` into the builder stage (and any workspace files
  needed by `backend/Cargo.toml`); add a CI Docker build.
- [ ] Use `umask 077` or pre-create backup/restore temp files with `0600` before
  writing.
- [ ] Make the backup destination writable on fresh installs (`StateDirectory` or
  documented/chowned `/var/backups/untamo`; align Docker bind-mount docs).
- [ ] Fix `check-health.py` so `max_sync_failures` is enforced independently of
  `min_sync_requests`; add boundary tests.
- [ ] Ensure CI builds the Docker image and exercises deploy scripts.

Relevant code: `deploy/scheduled-backup.sh`, `deploy/backup.sh`,
`deploy/restore.sh`, `deploy/Dockerfile`, `deploy/untamo-backup.service`,
`deploy/check-health.py`, `.github/workflows/ci.yml`.

### 12. Restore green CI and expand Android CI coverage

- [ ] Format `web` and `native-gui` so `cargo fmt --all -- --check` passes.
- [ ] Fix or replace the failing `android-actions/setup-android@v3` setup step so
  SDK license acceptance succeeds reliably.
- [ ] Build at least the required release ABI (`arm64-v8a`) in CI, not only
  `x86_64`; run Android-target clippy/lint/tests where practical.
- [ ] Add root `tools/untamo-dev` check/test coverage.
- [ ] Require CI green on the release commit before release sign-off.

Relevant code: `.github/workflows/ci.yml`.

---

## P1 — Correctness, persistence, and hardening

### 13. Web push lifecycle and permissions

- [ ] Reconcile/register an existing browser push subscription with the current
  session on startup/login; do not show `On` while the server has no subscription
  for that session. Reset `web_push_state` on logout/session end.
- [ ] Handle `pushsubscriptionchange` in the service worker and notify clients to
  re-register.
- [ ] Request `Notification.permission` synchronously from the click path before
  awaiting network config.
- [ ] Decide and implement logout behavior for the browser push subscription.
- [ ] Tests/manual: logout → login → push delivery; subscription rotation;
  denied permission; offline/slow config fetch.

Relevant code: `web/src/state.rs`, `web/assets/sw.js`.

### 14. Remaining web correctness fixes

- [ ] QR camera: feature-detect `BarcodeDetector` before `getUserMedia`, stop the
  stream and reset `scanning` on every error/return path; update release docs or
  expose an intentional release fallback.
- [ ] Fix dead periodic session retry: do not pre-set `LAST_SESSION_RETRY_MS` before
  calling `background_refresh_now`, and test recovery without focus/online events.
- [ ] Back off failed token refreshes instead of retrying every tick while offline;
  keep 401 distinct from transient errors.
- [ ] Route `popstate` through shared navigation guards for auth redirects, modal
  closing, and scroll handling.

Relevant code: `web/src/modals.rs`, `web/src/state.rs`.

### 15. Native desktop/Android persistence and lifecycle fixes

- [ ] Queue/merge offline timer completions so the next `/api/update` does not
  resurrect a finished timer and re-alert.
- [ ] Do not replace ringing alarm audio with timer completion audio; restore or
  queue audio ownership safely.
- [ ] Add revision/merge/CAS protection for concurrent GUI full-snapshot saves and
  background WorkManager sync writes.
- [ ] Rotate desktop logs on writes or periodically, not only when spawning a new
  detached process.
- [ ] Clear stale Android camera-permission results on modal close/generation.
- [ ] Push workers: recheck enabled state/generation under the lock before
  committing registration; don’t let an in-flight worker re-enable push after the
  user disabled it. Fix cleanup uniqueness/clear behavior and FCM sync coalescing
  (`ExistingWorkPolicy.KEEP` can drop a newer wake).
- [ ] Reapply exact-alarm scheduling on `MainActivity.onResume()` after permission
  grant.

Relevant code: `native-gui/src/ui/timers.rs`, `native-gui/src/app.rs`,
`native-gui/src/scheduler.rs`, `native-gui/src/platform.rs`,
`core/src/state/storage.rs`, `android/app/src/main/kotlin/com/untamo/app/`.

### 16. Backend security and validation hardening

- [ ] `/register-check` WebSocket: add per-message/connection rate limits, size caps
  for frames/password/email, idle timeout, and reconsider/limit email-existence
  feedback; add abuse negative tests.
- [ ] Throttle `/api/edit-user/{email}` password verification (per-user/IP) and
  test 429 enforcement.
- [ ] Clear password-reset token/time when the password changes; test old reset
  tokens fail.
- [ ] Review activation endpoints’ expired-session acceptance
  (`find_session(..., false, false)`) and either enforce expiry or document/test the
  intentional policy.
- [ ] Add missing negative tests: `/api/is-session-valid`, non-admin with
  valid-format admin token, non-owner on owner routes, owner targets on
  PUT/DELETE admin user routes, admin token revocation after logout/reset/demotion,
  QR expiry/inactive accounts, expired-session activation.

Relevant code: `backend/src/http/handlers/sockets.rs`,
`backend/src/http/handlers/users.rs`, `backend/src/http/handlers/auth.rs`,
`backend/src/routes/untamo.rs`, `backend/src/http/auth.rs`.

### 17. Backend/state persistence and sync semantics

- [ ] Owner settings: open temp files with mode `0600` before writing, fsync
  file/parent, propagate write/rename errors to return `500`, and update in-memory
  state only after successful persistence; test unwritable storage.
- [ ] `save_state`: do not copy a corrupt primary over the last known-good backup
  during recovery; preserve backup until the new primary is committed; add
  regression test.
- [ ] Offline sync flush: classify non-401 errors; surface/quarantine non-retryable
  4xx errors instead of counting them as pending and reporting success; add tests.
- [ ] Persist `webColors` before broadcasting/pushing; test failed persistence does
  not emit a live event.
- [ ] Return generic DB error messages from timer creation (log details
  server-side); add response-body test.

Relevant code: `backend/src/services/settings.rs`,
`backend/src/http/handlers/admin.rs`, `backend/src/http/handlers/users.rs`,
`backend/src/http/handlers/timers.rs`, `core/src/state/storage.rs`,
`core/src/sync_engine.rs`.

### 18. Developer tooling and documentation accuracy

- [ ] `tools/untamo-dev`: preflight fixed `--port` conflicts (or verify the spawned
  child owns the listener) so it cannot silently attach to a pre-existing stale
  backend; decide/fix `--no-ui` and `--test-session` semantics.
- [ ] Update `docs/RELEASE_READINESS.md` and `docs/ALARM_DELIVERY_TEST_PLAN.md`
  native test count (134 → 135); update `REVIEW_TODO.md` backend `untamo` count
  (18 → 20).
- [ ] Refresh release bundle size claims in `README.md`, `web/README.md`, and
  `docs/LEPTOS_FRONTEND_TODO.md` to match current assets.
- [ ] Update QR docs (`docs/PARITY.md`, `docs/EGUI_AND_ANDROID_TODO.md`,
  `docs/LEPTOS_FRONTEND_TODO.md`, `web/README.md`, `docs/CROSS_PLATFORM_TODO.md`)
  to state manual QR entry is debug-only.
- [ ] Clean duplicate/stale P1.4 notes in `docs/SYNC_CONTRACT.md`.
- [ ] Document `UNTAMO_SERVER_URL` and trusted-proxy configuration in
  `deploy/README.md`.

---

## P2 — Remaining release verification (from `RELEASE_READINESS.md`)

- [ ] Execute and record the physical Android device matrix (Doze/OEM/FCM/
  Keystore/alarm delivery, including push-disabled/network/server-unreachable and
  remote-edit scenarios).
- [ ] Execute and record desktop/browser alarm-delivery matrix rows and manual
  network-switch recovery evidence.
- [ ] Configure and verify production observability pipeline/dashboard/alerting,
  metrics collector schedule, and server log retention.
- [ ] Complete production-environment disaster-recovery drill (Docker/systemd
  volumes, remote Turso/PITR, live push credentials, offsite/encryption hook).
- [ ] Re-run security review against the production TLS/proxy/logging topology and
  verify physical Android Keystore fallback behavior.
- [ ] Approve release signing, record release-gate evidence, and confirm CI green on
  the release commit.

Do not mark P2 items complete without linked evidence (device/OS/build, timestamps,
logs, or CI run).

---

## Suggested implementation order

1. CI formatting + Android setup; fix P0 deployment scripts and Dockerfile so
   release infrastructure is trustworthy.
2. Core/web/native token isolation, trusted proxies, admin revocation, and
   scheduled alarm-cleanup data loss.
3. Service-worker caching, web offline alarms, WebSocket reconnect generation, and
   web/native session isolation fixes.
4. Android alarm delivery/action/reminder fixes and native single-instance/quit
   handling.
5. P1 persistence, push, security-hardening, and tooling/doc fixes with regression
   tests for every bug.
6. P2 device/production verification and release sign-off.

---

## Implementation progress — 2026-12-24 pass

### Fixed with regression coverage / verification

- [x] Credential isolation: core `ApiClient` omits auth headers on public auth
  endpoints, disables redirects, and clears credentials when `set_base` changes;
  web/egui QR login authenticate against a temporary client and only switch
  servers after success; server URLs are validated. Tests: core
  `unauthenticated_paths_do_not_send_tokens`,
  `changing_base_clears_credentials`; native QR parser validation; web wasm URL
  validation tests.
- [x] Session isolation: web clears cached account state/offline queues on new
  login; native stamps auth events with a generation, clears stale responses,
  clears API/admin state on logout/invalidation, and cancels stale sessions.
  Tests: native `stale_auth_event_after_transition_is_ignored`,
  `logout_clears_client_tokens_and_admin_state`.
- [x] Sync token rotation: core returns a retryable “session changed” error
  instead of `Unauthorized` when the sync token differs; non-401 non-retryable
  flush errors are surfaced. Tests: `unauthorized_sync_after_token_rotation_is_retryable_not_logout`,
  `sync_http_error_retryability_classification`; push sync events carry the
  token that produced them and are queued.
- [x] Admin elevation revocation: backend deletes admin rows on logout,
  password change/reset, demotion, deactivation, and deletion; clients clear
  admin/owner/API tokens and state. Tests:
  `admin_tokens_are_revoked_on_logout_and_password_change`,
  `password_change_invalidates_outstanding_reset_token` (also clears reset
  tokens).
- [x] Trusted proxy configuration (`UNTAMO_TRUSTED_PROXIES`) wired via config/env,
  documented for Caddy/Docker/systemd, with per-client throttle and forwarded
  origin tests: `trusted_proxy_headers_isolate_clients_and_rewrite_forwarded_origin`.
- [x] Scheduled cleanup deletes only alarms with no surviving devices and
  broadcasts deletions. Test:
  `scheduled_cleanup_preserves_shared_alarms_and_removes_orphans`.
- [x] Service worker: activation preserves runtime cache; only public static
  assets cached; `/admin/` and API paths excluded; navigation shells cached only
  for OK HTML with awaited writes; auth re-posted on controllerchange;
  subscription-change notification added; cache version bumped to v3.
  Verified with `node --check`; browser offline/update manual check remains.
- [x] Web offline alarms: `OFFLINE` alarms are scheduled, turn-off persistence is
  fixed, active tunes are prefetched, and missing audio shows a visible error;
  timer merge preserves locally finished newer timers. Web wasm tests updated.
- [x] Web session/QR fixes: validated server switching, new-login state reset,
  WebSocket generation/cleanup, popstate guards, session retry timestamp fix,
  refresh backoff, QR camera cleanup and debug-only manual fallback.
- [x] Web push: existing subscriptions are reconciled/registered with the current
  session; push state clears on logout; permission requested synchronously from
  the click path; subscription-change messages trigger re-check.
- [x] Native GUI: single-instance lock is enforced and no-tray exits hand off to
  the scheduler; QR login uses a candidate client; camera permission results are
  consumed only when awaited and cleared with camera stop; timer audio no longer
  overrides ringing alarm audio; stale timer completion is preserved across
  updates; settings modal clears auth/admin/owner state.
- [x] Android: paused-process notification actions go headless; headless alarm
  actions apply locally and mark offline before rescheduling; reminder receiver
  moves work off the main thread; caught-up scheduling excludes the fired
  `(id,dueAt)` pair while preserving other due alarms; exact alarms reschedule on
  resume; push workers recheck generation/enabled state and avoid stale cleanup
  clears; FCM sync queuing replaces instead of dropping wakes. Verified with
  `gradlew compileDebugKotlin` and `cargo ndk -t x86_64 check`.
- [x] Android DST/offset validation: alarm snapshots now carry the alarm's
  `modified` timestamp; fire/action validation accepts an offset-shifted due
  timestamp when the alarm is unchanged while still rejecting edits, deletes,
  device changes, and stale intents. Rust test:
  `snapshot_validation_tolerates_offset_shift_but_rejects_edits`.
- [x] Android timer reminders: due timers are completed and returned headlessly
  before scheduling future reminders (covering reboot/time-change misses);
  timer completion is local-first and baseline sync preserves/uploads the newer
  finished timer; reminder receiver work runs off the main thread. Rust test:
  `local_due_reminders_complete_and_report`.
- [x] Desktop log rotation: detached app/scheduler logs now copy-truncate in
  place on a background watcher (open append handle remains valid); test
  `live_log_rotation_preserves_old_content_and_open_append_handle`.
- [x] Concurrent state saves: persisted state carries a revision; GUI saves use
  compare-and-swap and three-way merge against externally updated state (alarm
  and timer entity merges preserve pending/local changes while keeping
  background/server updates). Tests: `checked_save_rejects_stale_revision`,
  `concurrent_gui_save_merges_background_state_changes`.
- [x] Backend hardening: register-check frame/message limits and idle timeout;
  edit-user password verification throttle (separate integration binary test to
  avoid shared-cache reset races); settings atomic writes now propagate errors
  and use private temp files; timer errors are generic; web colors persist before
  broadcast; activation endpoints check session expiry; owner settings handler
  returns 500 on write failure. Unit tests added for settings write errors and
  register-check limits.
- [x] Core persistence: backup is not overwritten with a corrupt primary during
  recovery. Test: expanded `load_recovers_previous_state_when_primary_is_corrupt`.
- [x] Deployment: scheduled backup propagates failures before prune/hook;
  restore removes stale WAL/SHM/journal sidecars and preserves sidecars in
  pre-restore snapshots; backup/restore/scheduled scripts set `umask 077`;
  Dockerfile copies `core/`; systemd backup service uses writable
  `StateDirectory`; check-health enforces absolute sync failures independently.
  Deploy tests expanded to 13 passing.
- [x] CI/tooling: enabled `RequestRedirect` web API feature; formatted all Rust
  crates; replaced failing Android SDK setup action with explicit sdkmanager
  setup; release build now includes `arm64-v8a`; deploy CI builds the Docker
  image; dev launcher rejects occupied fixed ports and no longer accepts the
  misleading `--no-ui` alias; `web/build.sh` now resolves its own path before
  `cd` so `./web/build.sh` and absolute invocations work.
- [x] Browser smoke E2E: `web/e2e-smoke.mjs` extended for offline-created
  alarms (cached WAV playback, turn-off persistence across offline reload,
  queued creation upload/cleanup on reconnect), profile edit/restore, admin
  login/user deletion/owner page/admin end-session, password-recovery and
  resend-activation dialogs, full registration + login/logout, and 390x844
  mobile layout overflow checks for pages/dialogs. Passed against a seeded
  backend in both default CBOR and forced-JSON modes.
- [x] Web mobile CSS fix: global `border-box`, removed the 410px body minimum
  width, restored alarm-editor max-height under border-box, and refreshed the
  13 Leptos reference screenshots/manifest after visual review.
- [x] Android emulator verification (AOSP API 29 `x86_64` emulator): login and
  device selection, Keystore-encrypted persisted token fields (`enc:...`),
  WorkManager baseline sync (`sync_result ... status=ok`), exact `AlarmManager`
  scheduling, background alarm firing (lateness 8-9 ms) with notification
  Snooze/Stop and foreground audio service, headless notification Snooze
  rescheduling + server sync, headless timer completion/reminder notification
  + server update + deep-link to Timers, and remote alarm-edit reschedule.
  Android wgpu fallback now probes Vulkan adapter limits (allowing
  noncompliant emulator adapters), prefers Vulkan when usable, and falls back
  to wgpu's GLES backend when Vulkan reports unusable limits; Android-target
  clippy and debug APK build verified. API 30/31/35 images hung during boot on
  this host, so API 35 E1 and physical-device rows remain open.
- [x] Docs: QR debug-only manual entry, `UNTAMO_SERVER_URL` and trusted proxy
  docs, test counts (`core` 85+8, backend 24 unit + 26 integration incl.
  edit-user rate-limit, native 142, web 6), sync contract cleanup, and release
  bundle sizes refreshed.
- [x] Backend negative authorization tests: `/api/is-session-valid` requires a
  valid session; non-admin sessions cannot use valid admin tokens; non-owner
  admins are rejected on owner routes; owner account PUT/DELETE is rejected for
  non-owner admins; admin token is rejected immediately after demotion; QR login
  rejects expired, deleted-user, and inactive-user tokens; activation endpoints
  reject expired sessions even with valid captcha/codes. Tests:
  `protected_routes_require_a_valid_session`,
  `sessions_rotate_expire_and_revoke_cleanly`,
  `admin_and_owner_authorization_boundaries`,
  `qr_login_rejects_expired_deleted_and_inactive_sessions`, and extended
  `activation_requires_server_side_captcha_and_activates_the_user`.

### Still open after this pass

- [ ] Final visual/mobile/browser review of new UI and offline alarm-ring UX on
  real browsers/devices (headless mobile layout checks and refreshed reference
  screenshots passed).
- [ ] Android API 35 E1 emulator verification and the physical device matrix
  (API 29 AOSP emulator smoke passed; API 35 E1 additionally requires resolving
  the API 35 image boot hang observed on this host).
- [ ] Production observability pipeline, production/Turso DR drill, TLS
  proxy/Keystore physical audit, and release signing remain required for
  release sign-off.
- [ ] Confirm CI green after pushing the latest changes (CI for pushed commit
  `a2be3e6` passed).

---

## Review pass — 2026-12-25 (HEAD `d9fbbff`)

Source review of the post-modularization tree. Verification run on this pass:

- `backend`: `cargo test --offline` — 75 tests passed.
- `core`: `cargo test --offline` — 85 unit + 8 transport tests passed;
  1 live-backend test ignored by design.
- `native-gui`: `cargo test --offline --lib` — 142 tests passed.
- Web WASM/browser, Android Gradle, and deploy suites were not re-run in this
  pass.

Post-fix verification (2026-12-25):

- `backend`: `cargo test --offline` — 76 tests passed; `cargo clippy --offline
  --all-targets -- -D warnings` — clean.
- `core`: `cargo test --offline` — 86 unit + 8 transport tests passed (1 ignored);
  `cargo clippy --offline --all-targets -- -D warnings` — clean.
- `native-gui`: `cargo test --offline --lib` — 144 tests passed; `cargo clippy
  --offline --all-targets -- -D warnings` — clean.
- `web`: headless Firefox WASM tests — 9 passed; `cargo clippy --target
  wasm32-unknown-unknown -- -D warnings` — clean.
- `deploy`: `python3 -m unittest discover -s deploy -p 'test_*.py'` — 13 passed.
- Docker Compose build was not run locally (no `deploy/.env` in the working
  tree); `.dockerignore` was added at the repository root.

### 1. Fix web offline alarm conflict ordering (data loss)

- [x] Fetch `/api/update` before flushing pending offline alarms in
  `web/src/state/sync.rs` (`refresh_data_inner` currently calls
  `flush_offline_alarms` before `client.update()`).
- [x] Flush only pending edits/inserts that survive `merge_server_alarms`
  (or otherwise honor the server `modified` timestamp) instead of sending every
  offline edit unconditionally.
- [x] Regression test: offline edit at T=100 on one client must not overwrite a
  newer server edit at T=200 on reconnect; a newer local offline edit must still
  flush.

Relevant code: `web/src/state/sync.rs:72-95`, `web/src/state/sync.rs:166-200`,
`backend/src/http/handlers/alarms.rs:117-170`, `core/src/domain/sync.rs:167-200`.

Evidence: `refresh_data_inner` now fetches the snapshot before merging and only
flushes `AlarmMerge::{offline_edits, offline_inserts}`. Test:
`state::wasm_tests::offline_edit_merge_only_flushes_pending_changes_that_beat_server`.

### 2. Guard web async work with a session generation

- [x] Add a session/auth generation (or token check) captured by every async
  operation that can mutate account state or clear the session.
- [x] Ensure stale `refresh_data_inner` / `background_refresh_now` /
  `refresh_session` / `login` / `login_with_qr` results cannot apply after
  logout or a newer login; stale 401s must not clear a new session and stale
  successes must not restore an old token or account snapshot.
- [x] Regression test: logout or re-login while `/api/update`,
  `/api/is-session-valid`, token refresh, or login are in flight; old response
  must be ignored.

Relevant code: `web/src/state/auth.rs:22-164`, `web/src/state/auth.rs:349-395`,
`web/src/state/sync.rs:72-164`.

Evidence: `web/src/state/runtime.rs` adds `session_generation`,
`bump_session_generation`, and `session_is_current`; account transitions bump
it and async auth/sync/admin/alarm/timer/device/web-push operations now guard
state mutations. Tests:
`state::wasm_tests::session_generation_invalidates_previous_async_results` and
`state::wasm_tests::clearing_session_state_resets_editor_and_web_colors`.

### 3. Stamp all native account-scoped events with auth generation

- [x] Add `generation` (or token) to remaining account-scoped `AppEvent`
  variants: `Action`, `WebColors`, `WebColorsSaved`, device/alarm/timer events,
  `AdminUsers`/`AdminAction`, `OwnerLoaded`/`OwnerSaved`, `EditProfile`,
  `AudioList`/`AudioLoaded`, `PushConfig`, `AlarmSynced`, etc.
- [x] Drop stale events centrally in `handle_event`, including stale
  WebSocket `Action` events and `ActionEvent::Unauthorized` from a previous
  socket/session.
- [x] Regression test: start an alarm/device/color request and a WebSocket
  event, logout, log in as another account, deliver old events; new account
  state must remain untouched and the new session must not be invalidated.

Relevant code: `native-gui/src/app/events.rs:9-130`,
`native-gui/src/app/handlers/sync.rs:95-107`,
`native-gui/src/app/session.rs:36-57`, `native-gui/src/app/tasks.rs`.

Evidence: all account-scoped `AppEvent` variants carry `generation`;
`AppEvent::generation()` is checked centrally in `handlers/mod.rs`; WebSocket
events are stamped when forwarded. Test:
`app::tests::stale_account_events_after_transition_are_ignored`.

### 4. Fix timer/ringing-alarm audio ownership

- [x] Web: never call `preview_tune` / `play_audio` for a finished timer while
  an alarm is ringing; do not let timer dismissal/restart call `stop_audio`
  unconditionally while an alarm is ringing.
- [x] Native: `dismiss_finished_timer` / `restart_finished_timer` must not stop
  audio belonging to a ringing alarm.
- [x] Regression test: complete a countdown timer while an alarm is ringing;
  the alarm tune must continue until the alarm is stopped/snoozed, and
  dismissing the timer popup must not silence the alarm.

Relevant code: `web/src/state/timers.rs:235-252`,
`web/src/state/audio.rs:95-100`, `web/src/state/tick.rs:16-30`,
`native-gui/src/ui/timers.rs:210-253`.

Evidence: web and native only stop timer audio when no alarm is ringing; web
skips timer sound while an alarm is ringing. Test:
`app::tests::dismissing_finished_timer_does_not_silence_ringing_alarm`.

### 5. Clear web modals/editor state on session end

- [x] Close modals and reset alarm-editor state in
  `reset_account_state` / `clear_session_fields` so logout or a 401 cannot
  leave the user menu or an alarm editor with previous-account data open over
  the login page.
- [x] Regression test: logout from the user menu and a 401 during alarm editing
  both leave the login page with no open modal and no retained editor data.

Relevant code: `web/src/state/store.rs:303-314`,
`web/src/state/util.rs:67-92`, `web/src/modals/settings.rs:597-599`,
`web/src/lib.rs:82-98`.

Evidence: `reset_account_state` closes modals and `clear_session_fields` resets
the alarm editor. Test:
`state::wasm_tests::clearing_session_state_resets_editor_and_web_colors`.

### 6. Reset native web colors when clearing a session

- [x] Reset `web_colors` to `default_web_colors()` in
  `PersistedState::clear_session` (matching web behavior) so colors from a
  previous account are not retained across logout/login.
- [x] Regression test: custom colors do not survive logout or account switch.

Relevant code: `core/src/state/mod.rs:172-186`.

Evidence: `PersistedState::clear_session` resets `web_colors` to
`default_web_colors()`. Test:
`state::tests::clear_session_resets_account_scoped_web_colors`.

### 7. Add backend bounds and quotas for user payloads

- [x] Enforce length/list-size caps for alarm label/tune/devices/snooze, device
  name/type, timer title/laps/devices, and web color keys/values; add per-user
  record quotas for alarms/devices/timers.
- [x] Return 400/413 on oversized payloads with regression tests; keep
  `/api/update` snapshot size bounded.

Relevant code: `backend/src/http/handlers/alarms.rs:35-88`,
`backend/src/http/handlers/alarms.rs:117-170`,
`backend/src/http/handlers/devices.rs:35-64`,
`backend/src/http/handlers/timers.rs:26-62`,
`backend/src/http/handlers/users.rs:292+`.

Evidence: new `backend/src/http/handlers/limits.rs` enforces field/list limits.
Per-user quotas default to 100 alarms / 32 devices / 100 timers, persist in
`settings.json`, and are editable through `GET/POST /admin/quotas` with an
admin session; the web and native admin pages expose quota fields. Tests:
`payload_bounds_and_record_quotas_are_enforced`,
`admin_session_can_edit_quotas_and_limits_are_enforced`, and
`settings::tests::update_quotas_persists_and_owner_update_preserves_them`.

### 8. Add a root `.dockerignore`

- [x] Exclude `**/target`, `.git`, `**/.env*`, `**/storage/app/*.sqlite`,
  `**/storage/app/settings.json`, `__pycache__`, and `build-project/` from the
  Docker build context.
- [x] Verify `docker compose -f deploy/docker-compose.yml build` still works and
  that local `.env`/SQLite test files are not copied into the builder stage.

Relevant code: `deploy/Dockerfile:4-6`.

Evidence: root `.dockerignore` added excluding build artifacts, local env
files, storage databases, and caches. Verified with a temporary
`deploy/.env`: `docker compose -f deploy/docker-compose.yml config --quiet`
and `docker compose -f deploy/docker-compose.yml build` both passed; build
context transfer dropped to 7.57 MB and local `.env`/SQLite/target files were
excluded.
