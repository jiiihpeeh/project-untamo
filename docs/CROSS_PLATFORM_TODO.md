# Cross-platform alarm clock — remaining TODO

Scope: remaining reliability, parity, sync/push, delivery, and verification work.
Platform coverage expansion is intentionally **out of scope** here (no iOS,
Windows/macOS desktop support, Linux X11, or broad new-device matrices).

Sources: `docs/PARITY.md`, `docs/EGUI_AND_ANDROID_TODO.md`,
`docs/LEPTOS_FRONTEND_TODO.md`, `docs/CBOR_PLAN.md`, `TODO.md`,
`android/README.md`, `web/README.md`.

## P0 — Alarm reliability when not in the foreground

- [x] Desktop: add start-at-login/autostart and a reliable background scheduling
      path so alarms still fire after logout/reboot without manually launching
      the app; document behaviour when the user explicitly quits.
      Implemented on Linux via an XDG autostart entry launching
      `untamo --background` into the tray/background; isolated dev sessions
      (`UNTAMO_EGUI_STATE`) and `UNTAMO_DISABLE_AUTOSTART=1` skip installation.
      Explicit Quit hands off to a detached headless scheduler so alarms/timers
      and periodic syncs continue.
- [x] Desktop: verify alarm scheduling across suspend/resume, clock changes, and
      timezone/DST changes.
      Forward wall-clock jumps keep the pending due so elapsed alarms ring on
      resume; backwards jumps and timezone/DST offset changes recompute the
      schedule. Also fixed persisted alarms so they ring when the server is
      unreachable (`SessionStatus::Unknown`) instead of requiring a valid
      online session.
- [x] Web: add a service worker / PWA strategy so alarms and notifications can
      fire without an open tab (or explicitly document the limitation in the UI).
      Added installable PWA manifest/icons and an app-shell/offline service
      worker; Settings now explicitly states that alarms only ring while the tab
      or installed app is open (closed-tab firing still requires Web Push).
- [x] Web: add Web Push / Background Sync for cross-device updates while the app
      is closed; keep local alarm scheduling authoritative.
      Backend accepts allowlisted standard browser Web Push endpoints
      (`webpush`/`webpush`) and delivers bodyless VAPID wake-ups with the push
      service origin as `aud`; Settings exposes a Background sync toggle; the
      service worker fetches/caches `/api/update` while closed, notifies open
      clients to refresh, applies cached updates on next launch, and shows a
      quiet notification when no client is open. Local alarm firing still
      requires an open tab/installed app.
- [x] Desktop: add periodic background refresh and retry session validation when
      the server was unreachable at startup.
- [x] Web: refresh state on `online`/`focus`/`visibilitychange` and poll every
      5 minutes while open, with session retry after transient startup failures.
- [x] Closed web client: remote alarm/device changes arrive via Web Push while
      the installed PWA is closed, and cached updates are applied on next launch.
- [x] Desktop: optional OS background service/scheduler that continues alarms
      and updates after the user explicitly chooses Quit (normal login autostart
      covers reboot/login while the tray process remains alive).
      Added a detached headless `untamo --scheduler` process spawned on Quit
      (when a persisted session exists). It watches the persisted snapshot,
      syncs via `sync_baseline` every 5 minutes (30-second retry), and launches
      the foreground app with `--ring <alarm-id>` when an alarm is due or
      normally when an applicable countdown timer finishes. File locks stop the
      scheduler when the GUI reopens and prevent duplicate schedulers; scheduler
      and launched-app logs go beside `state.json` (`scheduler.log`/`app.log`).
- [ ] Android: verify the always-available 15-minute WorkManager baseline sync
      independent of opt-in push, including offline queue flush and
      `AlarmManager` rescheduling. Core `sync_baseline` tests pass; API 29
      AOSP `x86_64` emulator verified WorkManager baseline sync results,
      exact `AlarmManager` scheduling, background alarm firing (8-9 ms
      lateness), headless timer completion/reminder/deep link, and remote-edit
      rescheduling. API 30+/API 35 images hung during boot on the current host,
      and offline queue flush plus the API 35 E1 run remain pending.

## P1 — Push and sync completion

- [ ] Run a real end-to-end FCM/autopush smoke test with a real Firebase
      project, `google-services.json`, and backend FCM credentials (or
      autopush-rs deployment).
- [ ] Verify push wake-ups while the app is backgrounded/killed and in Doze:
      headless snapshot sync, `AlarmManager` reschedule, and running-UI refresh.
- [x] Verify push edge cases: opt-in off, server disabled, expired/revoked
      subscription, FCM token rotation, logout/clear-settings cleanup, offline
      cleanup retry, session expiry, and bridge restart.
      Backend/core suites cover config disabled, invalid/expired endpoints,
      autopush/FCM registration/token refresh/keepalive/unregister, logout and
      session cleanup, offline cleanup retry, web-push 410 prune, config-error
      metrics, and retry/failure health counters; physical-device Doze
      behavior remains tracked separately below.
- [ ] Measure real background/Doze delivery latency; add a pinned high-priority
      FCM patch or upstream PR if normal priority is too slow.
- [x] Add push delivery metrics / health indicator and document alerting.
      Owner-authenticated `GET /admin/push-status` returns enabled/provider/
      integrated-FCM config, subscription/bridge counts, pending deliveries,
      delivery attempts/successes/failures/retries/pruned, config errors,
      last success/failure timestamps, and the last error; alerting guidance is
      documented in `android/README.md`.
- [x] Resolve optional `deploy/autopush/` deployment: integrated backend FCM
      bridge/push sender is the supported single-service path
      (`deploy/README.md`); `deploy/autopush/README.md` documents external
      autopush-rs configuration, pinned-deployment/ops guidance, secrets,
      backups, health, and VAPID rotation without shipping an unverified
      Compose stack.

## P1 — Feature parity and polish

- [x] Implement dedicated reminder scheduling/validation and non-alarm
      notification deep links.
      Added shared core reminder validation/scheduling for countdown timers
      (`validate_timer_reminder`, `next_timer_reminder_at`,
      `due_timer_reminder_at`, `timer_reminder_due`) plus headless completion
      (`complete_timer_reminder`) that persists finished timers and best-effort
      PUTs them. Android now has a separate `ReminderScheduler`/`ReminderReceiver`
      exact AlarmManager path (distinct from ringing alarms), validates stale
      broadcasts against persisted state, posts a `CATEGORY_REMINDER`
      notification on `untamo_notifications`, and deep-links taps to the Timers
      route via `nativeOnNotificationRoute`; desktop scheduler uses the shared
      reminder selection for due-timer handoff. Android x86_64 debug build and
      core/native tests pass; device/emulator verification remains pending.
- [x] Web: finish the circular drag/wheel time picker. Added wheel adjustment
      to `ClockCircularSlider` with per-field steps (hours/minutes/seconds) for
      both alarm time and timer pickers.
- [x] Web: add touch drag support to the circular clock sliders and infinite
      hour ruler (`touchstart`/`touchmove`/`touchend`, `touch-action: none`) in
      addition to mouse drag and wheel; alarm cards now toggle their action row
      on tap/click (with button click propagation stopped) so Edit/Active/Delete
      are reachable on touch devices.
- [ ] Web: final mobile/touch layout visual review and alarm-card popover
      parity signoff.
- [x] Web: improve QR camera fallback messaging for browsers without
      `BarcodeDetector`; move the audio tune cache from localStorage to
      IndexedDB (`untamo-audio` database) with legacy localStorage fallback and
      clear-on-logout. Manual token/payload entry is debug-only; release builds
      require a camera-capable browser or email/password login.
- [ ] Web: complete the reference screenshot comparison against the archived TS
      frontend and retire `old_experiments/front/` after signoff.
- [ ] Desktop: complete the manual/pixel comparison pass against the TS
      reference baseline and document accepted font/rendering tolerances.
- [x] Android: scroll the focused text field into view when the IME opens or
      focus changes; explicit `onPause` alarm-plan/baseline-sync refresh; haptic
      feedback on snooze/task-solve/turn-off completion; IME Next advances focus
      and Done/dismiss surrenders focus.
- [ ] Android: rotation/theme recreation testing on a device/emulator.
- [x] Android: MediaSession playback controls via Media3 `MediaSession` and
      `MediaStyleNotificationHelper.MediaStyle` on the foreground playback
      notification (system media controls/lockscreen).
- [x] Android: Keystore-backed encryption for session token fields
      (`token`, `ws_token`, `ws_pair`) in `state.json` via `StateSecretBox`
      AES-GCM and a `JNI_OnLoad`-registered core storage codec; legacy
      plaintext state remains readable and falls back to plaintext if the
      Keystore codec is unavailable.
- [x] Web accessibility basics: all modals expose `role="dialog"
      aria-modal="true"`, toast host is an `aria-live="polite"` status region,
      and Escape closes the top modal or alarm popover.
- [x] Web keyboard basics: alarm cards are focusable and toggle their action
      row with Enter/Space; modals have dialog semantics, Escape closes the top
      modal/alarm popover, and toasts use a polite live region.
- [x] Accessibility pass: AccessKit labels and roles on custom native controls
      and text inputs; all kittest harnesses enforce egui_kittest's
      accessible-name check. Keyboard tests cover tab order (including wrap),
      Escape modal close, checkbox/button activation, and slider arrow keys;
      WCAG AA contrast tests cover palette, input, form, muted, and disabled
      tokens in both themes; high-DPI (2x) and 1.5x zoom mobile layout checks
      keep controls accessible. Remaining manual device screen-reader and
      large-font review is tracked in `docs/EGUI_AND_ANDROID_TODO.md`.
- [x] Performance: web fast tick only updates the reactive clock/timer state
      while the stopwatch or a countdown timer is running (or an alarm is
      ringing), avoiding idle 30 Hz signal updates; desktop windowless tray
      loop sleeps up to 250 ms when idle and wakes precisely for the next alarm
      or running countdown timer (down from a fixed 50 ms poll).
- [ ] Performance/battery pass remaining: memory/texture leak checks, APK
      size/startup time, and push/worker battery/network impact.

## P1 — Build, release, and deployment

- [x] Add CI covering `cargo fmt --check`, clippy, backend/core/web/native tests,
      wasm checks, Android debug/release builds, and snapshot tests.
      `.github/workflows/ci.yml` runs backend/core fmt+clippy+tests, web
      fmt+wasm clippy+Rust minifier+release build, native fmt+clippy+tests+
      package smoke, Android debug+release x86_64 builds, and deploy-config
      validation.
- [x] Extend the root release flow beyond web+backend to build/package the
      existing desktop client and Android artifacts, with versioning and
      checksums. `./build.sh` now packages the Linux desktop client
      (`native-gui/package-linux.sh`) and writes `build-project/SHA256SUMS`;
      set `UNTAMO_BUILD_ANDROID=1` to also build/package release APK/AAB
      artifacts.
- [x] Package the existing Linux desktop build (installable bundle, desktop
      entry, icon installation, autostart hook). `native-gui/package-linux.sh`
      emits a versioned `untamo-desktop-linux-<arch>-<version>.tar.xz` with the
      binary, icons, desktop/autostart templates, README, and `install.sh`
      (`--prefix` support).
- [x] Add production deployment documentation/artifacts: Docker or systemd,
      TLS reverse proxy, backups, migrations, secret management, and health
      checks. Added `deploy/` with `Dockerfile`, `docker-compose.yml`,
      `.env.example`, `untamo.service`, `Caddyfile`, `backup.sh`, and
      `README.md` covering secrets, TLS/WebSockets, upgrades, migrations,
      backups/restore, health checks, and VAPID/FCM push rotation.

## P2 — Verification and documentation

- [x] Add integration tests against a temporary `backend` instance covering all
      REST endpoints, auth/activation/reset/QR, offline alarms, two-session WS
      sync, audio downloads, admin/owner flows, and push config/subscription.
      Backend integration suites cover auth/activation/reset/QR, CRUD, timers,
      colors, admin/owner, and push; core `sync_engine` covers offline/sync;
      `core/tests/live_backend.rs` (ignored by default, run with
      `UNTAMO_LIVE_SERVER`) now exercises CBOR REST/WS, devices, alarms, timers,
      web colors, profile edit, QR token/login, token/ws refresh, captcha,
      WAV/Opus audio, emoji, admin/owner, push config, and logout against a
      temporary backend (verified locally).
- [x] Add `wasm-bindgen` tests for CBOR/JSON transport helpers/content-type
      decoding, model round-trips, alarm-time/domain helpers, localStorage state
      persistence, and IndexedDB audio cache round-trip/clear (4 tests run in
      headless Firefox via `wasm-bindgen-test-runner`; wired into CI).
- [x] Add dependency-free browser smoke E2E (`web/e2e-smoke.mjs`, Node
      built-ins + Chrome DevTools Protocol) covering login, Welcome device
      selection, alarm list/card tap expansion, alarm create + delete flow,
      Edit Alarm and Add Alarm dialogs, Settings dialog + Escape close, Device
      Options modal, Stopwatch/Timers route navigation, and uncaught page
      exception checks; verified locally against a temporary backend.
- [ ] Expand the web E2E matrix for both CBOR and forced JSON fallback: auth
      flows, devices/QR, full alarm CRUD/offline/editor/time, watcher/play
      alarm/task/snooze, settings/colors, profile/admin/owner, notifications,
      audio, and WS sync.
      `web/e2e-smoke.mjs` now runs in both CBOR and forced-JSON modes (via
      `localStorage["untamo-force-json"]` / `UNTAMO_E2E_FORCE_JSON=1`),
      verifies REST `Content-Type` and WebSocket subprotocol negotiation, and
      covers login/logout, alarm list/create/edit/toggle/delete, remote alarm
      add/edit/delete over the action WebSocket, Settings (theme, toolbar,
      time format, color scheme save/delete), About/Profile/session refresh,
      device QR pairing modal plus add/edit/delete, Stopwatch
      start/lap/stop/reset, Timers create/pause/resume/delete, and uncaught
      exceptions; remaining flows listed above are still pending.
- [x] Update `native-gui/tests/reference/capture.mjs` to capture the Leptos
      build instead of Vite; refresh manifest/README.
      Rewrote the capture script as a dependency-free Node/CDP runner against
      the backend-served Leptos build, writing 13 PNGs + `manifest.json` to
      `native-gui/tests/reference/leptos/` while preserving the legacy TS
      baseline in the parent directory; verified locally against a temporary
      seeded backend.
- [x] Reconcile stale checklists and notes in `docs/PARITY.md`,
      `docs/EGUI_AND_ANDROID_TODO.md`, `docs/LEPTOS_FRONTEND_TODO.md`, and
      `README.md` (updated snapshot counts, remaining-item lists, PWA/Web Push,
      desktop background reliability, Android UX polish, push metrics, CI, and
      deployment status).
- [x] Run the final verification pass: backend/core/native/web tests,
      fmt/clippy, release web build, desktop release build, Android debug +
      release builds, and snapshot tests; record results.
      Verified locally: backend fmt/clippy + full tests (18 unit, 4 CBOR,
      3 compression, 7 push, 14 untamo), core fmt/clippy + 36 unit + 8
      CBOR/WS transport tests, native fmt/clippy + 86 tests (including 27
      snapshot tests), web fmt/wasm clippy + release build + Rust minifier +
      JS/SW syntax, Android x86_64 debug and unsigned release builds, and
      release Linux desktop package. External real-device/emulator verification
      items remain tracked above.

## Definition of done

- [ ] Alarms ring reliably on each supported client even when the app is not
      actively open (within documented OS/browser constraints).
- [ ] Cross-device sync works while clients are closed/backgrounded via a
      documented push or periodic-sync mechanism.
- [ ] Real FCM/Doze push flow is verified end-to-end, with fallback behavior
      tested.
- [ ] Remaining parity, accessibility, and performance items are complete or
      explicitly documented as accepted divergences.
- [ ] CI and release packaging cover every existing client and backend.
