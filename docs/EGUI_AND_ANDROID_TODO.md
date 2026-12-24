# EGUI Frontend + Android — TODO / Implementation Plan

Status: **In progress** (first desktop slice implemented; see `docs/PARITY.md`)  
Date: 2026-12-19

### Progress snapshot

- [x] Workspace scaffold: `core` (headless) + `egui` (eframe 0.38, wgpu).
- [x] Inter font embedding, light/dark palette, custom widget kit, modal/toast framework.
- [x] Core API client, models, domain alarm-time/formatting/validation, persistence, WebSocket action/register-check loops.
- [x] Desktop flows verified against `backend`: login/session restore, register screen, activation/password reset UI, Welcome/devices, device CRUD, alarm list/editor/CRUD/toggle, settings/colors, user menu/profile, admin/owner screens.
- [x] Alarm execution: watcher, PlayAlarm screen, press-hold snooze, turn-off, Close Task modal, 5-minute auto-snooze, audio cache/playback and tune preview/refresh.
- [x] React SVG icon system: imported Lucide + inline SVGs, cached tinted rasterization helper, icon buttons and device icons throughout the UI.
- [x] QR pairing dialog with generated QR and 15s refresh; QR login modal with live camera preview/scanning (shared Rust `camera-rs` + `rqrr` worker with egui texture preview), stop/cancel camera release, JSON payload handling and debug-only manual fallback; emoji picker with categories/search using backend emoji data.
- [x] Android host bring-up (`android/` + `android/build.sh`): Gradle 9.3.1 / AGP 9.1.0 built-in Kotlin, GameActivity `MainActivity`, wgpu/Vulkan `android_main`, launcher icons, manifest/themes, edge-to-edge insets bridge, IME text/selection/password bridge (works around winit 0.30.13 dropping GameActivity `TextEvent`s), Back handling/backgrounding, runtime CAMERA permission + shared `camera-rs` Camera2 scanner, internal-files state path and `10.0.2.2:3001` emulator default server. Verified on API 35 x86_64 emulator: login/IME entry/password masking, device selection, alarm create/list, Camera2 preview + release, Back closing modal/backgrounding, state restore, wgpu Vulkan logs.
- [x] TypeScript frontend reference baseline: `native-gui/tests/reference/` now
      contains a reproducible Puppeteer capture script (`capture.mjs`), 13
      reference PNGs, `manifest.json`, and `README.md`. Captures cover login,
      alarms (light desktop/dark mobile), settings (light desktop/dark mobile),
      device options, alarm editor, alarm colors, about, user menu, profile,
      add device, and register against a temporary seeded `backend` server
      with animations disabled. Documented known differences (old TS logo,
      narrow Settings overflow in TS vs native responsive layout, dense TS Add
      Alarm grid vs native stacked form, Android-only settings rows); pixel
      diff comparison remains manual. Comparison pass aligned alarm-card width
      (80% content-box reference width) and centered header/column text, and
      changed the User Actions Log Out button to the reference error-outline
      style.
- [x] `egui_kittest` snapshot harness: `UntamoApp::draw` is shared with the
      desktop eframe loop and a test-only constructor drives the real app UI
      under wgpu snapshots. 27 checked-in golden snapshots cover login (light
      desktop/dark mobile), register, activate, reset password, alarm list
      (light desktop/dark mobile), settings (light desktop/dark mobile),
      device options (long wrapped name), alarm editor (light desktop/dark
      mobile), welcome, play alarm, user menu, profile, alarm colors, about, QR
      login, QR pairing, add device, delete alarm, timers, stopwatch, and
      related states; admin/owner narrow layouts are covered by
      accessibility/semantic kittest assertions.
      Snapshot harness runs are serialized because concurrent wgpu/llvmpipe
      contexts can crash in-process. Update goldens with
      `UPDATE_SNAPSHOTS=1 cargo test -p untamo-egui --lib kittest_tests` from
      `native-gui/`. Also fixed alarm-card grid minimum widths so single device-name
      words like "Desktop" are not split mid-word on narrow phones while dates
      wrap at spaces. Weekday selectors now use equal-width centered toggle
      columns like radio groups, and dark-mode inputs/auth forms use dedicated
      darker field backgrounds with light text and high-contrast form labels.
- [x] Android battery-optimization education + notification channel
      validation: Settings shows live Battery optimization status (`Optimized`
      / `Unrestricted`, `PowerManager.isIgnoringBatteryOptimizations`) with an
      Allow button that opens the system ignore-battery-optimizations request
      dialog (falling back to the settings list), plus updated guidance text;
      the `untamo_alarms` channel is created at startup and validated for high
      importance in Settings (`High importance` / `Limited` with an Open button
      to channel settings); generic app alerts validate the
      `untamo_notifications` channel importance and fall back to toast when the
      channel is blocked. Verified on API 35 x86_64 emulator (status updates
      live after allowing).
- [x] Android mobile responsive polish: Device Options table wraps long
      device names with dynamic row heights and compact narrow columns;
      Admin page stacks buttons/ID/Email and aligns Active/Admin/Delete
      columns; Owner page stretches inputs, stacks Server/Port and SMTP
      toggles, uses a responsive Session Length grid with touch-safe value
      boxes (no accidental DragValue changes while scrolling) and full-width
      Apply/Cancel actions. Verified on API 35 x86_64 emulator.
- [x] Android release/arm64 packaging: adaptive launcher icon (foreground
      PNGs + anydpi-v26 XML), `version.properties` with env/Gradle version
      overrides, R8 minify + resource shrinking with JNI/GameActivity/
      WorkManager/Room keep rules, env-configured release signing, per-ABI
      split APKs (`arm64-v8a`, `armeabi-v7a`, `x86_64` all built at once by
      default; `ABI_SPLITS=0` universal fallback) and AAB output, reproducible
      `--locked` build script with output paths. Verified release x86_64
      installs/launches on API 35 emulator and arm64-v8a release APK is a
      valid signed aarch64 package.
- [x] Android baseline background sync: WorkManager 15-minute periodic
      `BaselineSyncWorker` (network-constrained, always available regardless of
      push opt-in) plus on-demand one-time syncs, calling headless Rust
      `sync_baseline` to refresh `/api/update` + web colors, preserve/flush
      queued offline alarm edits/inserts, and reschedule `AlarmManager`; UI
      reloads the persisted snapshot on sync events. Verified on API 35 x86_64
      emulator: periodic job scheduling, offline headless snooze -> queued
      one-time flush to server with reschedule, and session/logout
      schedule/cancel handling.
- [x] Android M5 core: backend `.opus` caching on Android; Media3/ExoPlayer foreground `AudioPlaybackService` (`USAGE_ALARM`, audio focus request, wake lock, looping/volume, ongoing playback notification + Stop action, preview/ring crossing JNI) verified decoding Ogg Opus and looping; `AlarmScheduler` + Rust `nativeComputeNextAlarm` exact `setExactAndAllowWhileIdle` scheduling/persistent snapshot, reschedule on state saves/boot/time/timezone/package-replaced; `AlarmReceiver` background firing from a killed process starts foreground alarm audio + high-priority/full-screen notification; alarm deep-link extra routes cold-start and `onNewIntent` directly to PlayAlarm. Verified on API 35 x86_64 emulator including background kill/relaunch and Opus playback.
- [x] `cargo test --workspace` (54 tests), `cargo clippy --workspace --all-targets`, `cargo fmt --check`; Android x86_64 `cargo ndk check` and debug APK build/install. `eframe` uses `wgpu_no_default_features` with explicit wgpu Vulkan/Metal/DX12 features; the Android target also enables wgpu's `gles` fallback feature (so its transitive `wgpu-hal` GLES support pulls `glow` only for that backend; desktop builds keep no `glow` dependency).
- [x] Desktop shell integration: Untamo taskbar/window icon, system-tray icon with Show/Hide + Quit menu (Linux StatusNotifierItem via `ksni`; Windows/macOS `tray-icon`), true hide-to-tray (Wayland window closes/destroys its toplevel so it leaves the taskbar/alt-tab; app stays alive in hidden loop and recreates the window on tray Show or alarm), taskbar icon via `untamo.desktop` + hicolor `untamo.png` under `$XDG_DATA_HOME` on Wayland plus direct `xdg_toplevel_icon_v1` (name + 32/128px SHM buffers) for the window frame/taskbar icon, and alarm activation restoring/focusing the window and opening PlayAlarm. Verified under headless labwc native Wayland with wgpu/Vulkan: window launch, desktop-entry/icon install, ksni tray registration, tray Hide (window gone from compositor/taskbar, process alive), tray Show (new window rendered), and hidden-alarm pop-up into PlayAlarm; eframe X11 backend is disabled on Linux.
- [x] Desktop parity pass: circular ClockWindow time picker, ISO date input,
      AlarmPop, Admin Info popover, desktop OS notifications with type routing,
      offline alarm queueing/sync merge, settings density clamp, navbar/logo
      animations + reduced-motion opt-out, colored desktop emoji.
- [x] Alarm card + ClockWindow fidelity pass: 80% centered card container with
      `px-4`/`p-2`/`card-body` gap metrics, centered three-column main row,
      stable hover action row (previous-frame hit rect so controls stay
      reachable; touch-tap toggle) with aligned Edit/Active/Delete columns;
      `react-circular-slider-svg` geometry/colours/rounded arcs/shadowed handle
      at 125px; persistent slider/arrow edits; raw-event time-field wheel with
      20ms debounce, 150ms 3x/4x acceleration, left-hours/right-minutes split
      and midnight wrap. Verified with headless labwc + virtual pointer
      click/drag/wheel and unit tests.
- [x] Desktop background reliability and release/push follow-ups: XDG
      autostart entry launching `untamo --background` hidden in the tray,
      detached headless `untamo --scheduler` handoff on explicit Quit (periodic
      baseline sync, alarm/timer due detection, `--ring` foreground relaunch,
      GUI/scheduler file locks), offline persisted-alarm ringing while the
      server is unreachable,
      suspend/resume forward-jump ringing and timezone/DST rescheduling,
      hidden/background periodic refresh + session retry, Linux desktop
      packaging (`native-gui/package-linux.sh`), owner `GET /admin/push-status`
      metrics/health, production `deploy/` artifacts, CI workflow, and Android
      haptics/IME-dismiss/scroll-into-view/pause refresh. Web gained PWA/Web
      Push background sync, touch drag/tap actions, and wheel time pickers.
- [ ] Remaining items: desktop/reference visual
      comparison pass, real-device FCM/Doze smoke, and emulator re-verification
      of baseline WorkManager sync (current headless AVD launch crashed in
      SwiftShader wgpu).
- [!] Known simplifications are recorded in `docs/PARITY.md` (date field is
      text input rather than native calendar popup, desktop audio uses backend
      WAV while Android/web use Opus, browser QR scanning needs
      `BarcodeDetector` with debug-only manual fallback; Android audio is
      implemented via Media3 ExoPlayer).
- [x] **CBOR native wire transport:** `backend` negotiates CBOR
      (`application/cbor`) on **every REST endpoint** (JSON APIs, `/v1/fcm/*`,
      error bodies, 404 fallback, binary captcha/audio as CBOR byte strings, and
      `/ping` as CBOR `null`) and on WebSocket messaging (`untamo.cbor`
      subprotocol, per-connection `WsHub` format, binary CBOR `/action`
      broadcasts, CBOR `/register-check`) while keeping JSON the default for
      the web frontend and old clients. `untamo-core` prefers CBOR HTTP/WS and
      automatically falls back to JSON for legacy/external servers (including
      `/v1/fcm/*` push bridge; Google FCM/OAuth stay JSON). Verified live on a
      temporary `backend` server and on the API 35 x86_64 emulator (CBOR
      login, `/api/update`, web colors, Opus audio download, `/action`
      WebSocket), with JSON/CBOR mixed unit/integration tests. Details:
      `docs/CBOR_PLAN.md`.

- [ ] **In progress — Leptos web frontend migration:** the TypeScript/Preact
      frontend in `old_experiments/front/` is being replaced by a Leptos 0.8 CSR Rust/WASM SPA
      in `web/` using CBOR by default with JSON fallback. Initial app shell,
      auth, devices, alarms/editor/watcher, settings/profile/admin/owner and
      live CBOR WebSocket sync are working; `backend/public/` now serves the
      Leptos release bundle. Remaining parity items and checklist:
      `LEPTOS_FRONTEND_TODO.md`.

Goal: build an alternative native frontend in `native-gui/` that reproduces the live
TypeScript frontend in `old_experiments/front/` **1:1 in looks and behaviour**, and ships as a
native **Android** app with the same UI plus the platform integrations a
browser cannot provide (background alarms, native audio, notifications, camera
QR scanning, and **opt-in push sync via self-hosted
[mozilla-services/autopush-rs](https://github.com/mozilla-services/autopush-rs)**).

Backend contract is the Rust/Laravel backend in `backend/`. Existing
frontend/API behaviour must stay unchanged. The only server additions are
additive and opt-in: Web Push subscription/config endpoints and a push wake-up
sender (disabled unless configured).

---

## 1. Locked technical decisions

- **UI stack:** `eframe` + `egui` **0.38.x** (pin exact version in lockfile),
  `egui_extras` for images/SVG, `egui_kittest` for headless widget/snapshot
  tests. Edition 2024; eframe 0.38 requires Rust >= 1.95 (toolchain here is
  1.100).
- **Renderer: `wgpu` on every platform.**
  - Explicitly select `Renderer::Wgpu` on desktop and Android.
  - Do **not** enable the `eframe/glow` feature. Do not copy the
    `hello_android` example's glow setup.
  - Android prefers Vulkan, as in the `rust-android-examples/agdk-eframe`
    pattern. `run_android` probes Vulkan adapter limits (allowing
    noncompliant emulator adapters) and falls back to wgpu's GLES backend when
    Vulkan reports unusable limits (for example `max_buffer_size = 0` on the
    API 29 emulator); desktop continues to use Vulkan by default. Never use
    `eframe`'s glow renderer or `egui_glow`.
- **QR camera scanning:** desktop uses the shared Rust `untamo-egui::qr_camera`
  worker (`camera-rs` V4L2/AVFoundation/Media Foundation + `rqrr` pure-Rust QR
  decoding + egui preview texture). Android uses the Tauri barcode-scanner
  pattern: a native CameraX `PreviewView` overlaid on the egui preview rect,
  CameraX `ImageAnalysis` (`KEEP_ONLY_LATEST`, 1280×720) forwarding the Y-plane
  luminance buffer over JNI to the shared Rust `rqrr` engine, and a native
  `ScaleGestureDetector` for pinch zoom (CameraX `setZoomRatio` when hardware
  zoom exists, preview-scale fallback otherwise). Both paths share the
  same QR login submission/error handling in Rust; the Android host also handles
  runtime `CAMERA` permission and optional camera hardware declaration.
- **Android host:** thin Gradle + Kotlin app wrapping eframe via AndroidX
  **GameActivity** (`eframe` feature `android-game-activity`,
  `androidx.games:games-activity:4.4.0`, `android-activity` glue, no prefab).
  - Chosen over `NativeActivity` because GameActivity is AppCompat-based and
    provides proper soft-keyboard/IME support, which Untamo needs for email,
    passwords, alarm labels, server URLs, etc.
  - Build the Rust `cdylib` with `cargo-ndk` into `jniLibs`; Gradle packages
    the APK/AAB. Do not use `cargo-apk` for the product build (it can still be
    used for a throwaway spike).
- **Native platform code is isolated behind a `Platform`/service boundary.**
  Desktop and Android share all app state, API, domain logic and egui UI.
- **Android background sync is opt-in via self-hosted autopush-rs (Web Push).**
  - **Self-hosted only:** Mozilla's public Push service is tied to Firefox's
    FCM app credentials and cannot accept our custom Android app. Run a pinned
    `autopush-rs` (`autoendpoint` + `autoconnect` + Redis/Valkey using its
    `redis` feature) and our own Firebase project.
  - **Transport:** Android registers with autoendpoint through the **FCM
    bridge** (`/v1/fcm/{app_id}/registration`), receives FCM data messages via
    `FirebaseMessagingService`, and never relies on a background WebSocket.
  - **backend is the Web Push Application Server:** it owns a VAPID P-256
    key pair and sends **content-free wake-up pushes** (empty body, `TTL`,
    `Topic: untamo-sync`, VAPID v2 authorization) to the subscription endpoint
    after state mutations. The push is only a hint; the app pulls canonical
    state from the existing authenticated API. No alarm data travels through
    FCM, so RFC 8291 payload encryption/decryption is not required initially.
  - **Opt-in, default off:** enabled per Android install from Settings after
    the server advertises push capability and an FCM token is available.
    Disabling or logging out unregisters both server and autopush
    subscriptions. Devices without Google Play services keep the local
    snapshot + WorkManager sync fallback.
  - **Push is never the alarm trigger:** exact local `AlarmManager` scheduling
    still fires alarms; autopush only refreshes the local alarm/device/settings
    snapshot and reschedules the local alarm plan.
- **Android-only background reliability is an intentional superset** of the
  browser frontend (see §6).
- **Scope:** new `native-gui/` crate (headless core + egui app), new
  `deploy/autopush/` stack, additive push support in `backend/`; `old_experiments/front/`
  stays the web frontend, `old_experiments/back_go/` stays reference-only. Existing experiments
  in `old_experiments/iced-gui/` and `old_experiments/dioxus/` may be used for API/idea lookup, not copied as
  UI.

### Non-goals

- Stopwatch and countdown timer UI was later requested and added beyond the
  original `old_experiments/front/` parity baseline: saved stopwatch sessions
  and countdown timer state sync through the backend timer API (`/api/timers`,
  `/api/timer`, `/api/timer/{id}`) and WebSocket `timerAdd`/`timerUpdate`/
  `timerDelete` broadcasts. Timers carry a `devices` selection and show a
  finished-timer popup; stopwatch sessions export as CSV or XLSX (local writer
  in egui, frontend CSV and `/api/stopwatch/export.xlsx` in web) through native
  save dialogs on desktop, File System Access save picker on web, and SAF
  `ACTION_CREATE_DOCUMENT` on Android.
- Database storage migrated to Turso/libSQL for embedded local and networked
  deployments; legacy Mongo-era admin fields removed.
- No web/WASM egui build required.
- No push for the web or desktop frontends; they keep their existing
  WebSocket sync. No APNs/iOS work. No use of Mozilla's hosted push
  endpoints; only a self-hosted autopush-rs deployment.
- No support for Android devices without Google Play services for push sync;
  those devices use the local snapshot + WorkManager fallback (no FCM).
- No push payload data/alarm contents in v1: wake-up cues only. Encrypted
  Web Push deltas can be added later (would extend the `backend` subscription
  payload with client RFC 8291 keys; the autopush bridge registration shape is
  unchanged).
- No redesign, new features, or new pages beyond Android platform affordances
  (permission prompts, background service/notifications, Android-only opt-in
  push-sync controls).
- Do not add extra features beyond the reference unless separately requested (stopwatch/timer UI was explicitly requested later).

---

## 2. Reference inventory (what "1:1" means)

Capture these before writing UI code. The live TS app is the source of truth for
layout, colours, sizes, copy, and state transitions.

### Routes (`old_experiments/front/src/ui/Router.tsx`)

`/` and `/login` → LogIn; `/register`; `/welcome`; `/alarms`; `/activate`;
`/admin`; `/owner`; `/reset-password`; `/play-alarm`; `/clueless`. Unknown
paths currently fall back to LogIn. Navigation is driven mostly by
`Navigator.tsx` redirects based on session status and selected device.

### Live screens / overlays

- **App shell:** `App.tsx`, `NavGrid.tsx`, `Navigator.tsx`, `ui/Toast.tsx`,
  `User/Theme.tsx`.
- **Auth:** `LogIn.tsx`, `Register/Register.tsx` + `RegisterBackend.ts`,
  `User/Activate.tsx`, `ResetPassword.tsx`, `PasswordForgot.tsx`,
  `ResendActivation.tsx`, `User/LogOut.tsx`.
- **QR/server:** `ServerLocation.tsx`, `QR/QrLogin.tsx`,
  `QR/QRPairingDialog.tsx`, `QR/GenerateQRPairingKey.tsx`, `QRStore.ts`.
- **Welcome/devices:** `Welcome.tsx`, `Device/*`, `deviceStore.ts`.
- **Alarms:** `Alarms/Alarms.tsx`, `AddAlarm.tsx`, `EditAlarm.tsx`,
  `DeleteAlarm.tsx`, `AlarmPop.tsx`, `AlarmWatcher.tsx`, `PlayAlarm.tsx`,
  `AddAlarmButton.tsx`, `calcAlarmTime.ts`, all `AlarmComponents/*`,
  `alarmStates.ts`, `stringifyDate-Time.ts`, `alarmStore.ts`.
- **Settings/profile/theme:** `User/Settings.tsx`, `Theme.tsx`, `Colors.tsx`,
  `ChangeColors.tsx`, `LoadColors.tsx`, `SaveColors.tsx`,
  `PressSnoozeSlider.tsx`, `ClearSettings.tsx`, `UserMenu.tsx`,
  `EditProfile.tsx`, `options/radio/enum` helpers, `settingsStore.ts`.
- **Audio:** `audioStore.ts`, `audioDatabase.ts`.
- **Admin/owner:** `Admin/Admin.tsx`, `AdminLogIn.tsx`, `AdminConfirm.tsx`,
  `AdminPop.tsx`, `Owner.tsx`, `adminStore.ts`.
- **Misc:** `About.tsx`, `Clueless.tsx`.
- **Unused in active `App.tsx`:** `AppAlert.tsx`, `AlarmNotification.tsx`,
  legacy `components/ui.tsx` and `old_experiments/front/src/ui/*` except `Toast.tsx` and icons.
  Do not port dead UI unless a real need appears.

### Assets to reuse or reproduce

- `old_experiments/front/public/favicon.svg`, `old_experiments/front/src/stores/logo.svg` (alarm-clock nav
  logo), `old_experiments/front/src/components/Alarms/logo.svg`, `old_experiments/front/public/fonts/Inter.woff2`.
- All Lucide icons in `old_experiments/front/src/ui/icons.ts` plus the inline icons in
  `old_experiments/front/src/ui/icons/index.tsx`, `ClockWindow.tsx`.
- `old_experiments/front/src/stores/rooster.json` (offline fallback audio seed).
- Backend-served assets: `/assets/emoji-data.json`, `/audio-resources/*.opus`.
- DaisyUI/Tailwind look: default light/dark theme, `.UserForm` /
  `.UserFormDark`, radial blue navbar gradient, alarm-card colours, modal,
  toast, button/input/toggle/radio/range/table/card/alert/collapse styles,
  animations (`AlarmMessage`, `AlarmClock`, `LogoClock`).

---

## 3. Architecture

```text
core/                       # headless shared core: no egui/eframe/wgpu dependencies
  Cargo.toml
  src/
    lib.rs
    api/                    # reqwest+rustls client, DTOs, action/register WS,
                            # push config/subscription API
    domain/                 # pure logic ported from TS
      alarm_time.rs         # calcAlarmTime.ts (tested against TS fixtures)
      alarm_form.rs         # alarmStates.ts defaults/validation/normalisation
      formatting.rs         # timePadding, 12/24h, dates, weekdays
      settings.rs           # defaults, colour merging, timing conversions
      validation.rs         # email/password/profile/device rules
    state/                  # AppState + slices + persistence + selectors
      slices/               # session, devices, alarms, audio, admin, settings, ui
      storage.rs            # versioned state, atomic writes + lock, audio cache
      daemons.rs            # refresh, session check, ws reconnect, clock-jump, timers
      sync_engine.rs        # shared pull/sync used by UI and headless push worker
    push/                   # opt-in autopush client state machine
                            # (registration, FCM token update, check-in, unregister)

native-gui/                 # untamo-egui package: eframe app (lib + desktop bin + Android cdylib)
  Cargo.toml
  Cargo.lock                # commit lockfile (exception to root **/Cargo.lock ignore)
  build.rs
  assets/                   # Inter, colour emoji config, SVG logos/icons, app icon
  src/
    lib.rs                  # shared setup; #[cfg(target_os = "android")] android_main
    main.rs                 # desktop entry: eframe::run_native(..., Renderer::Wgpu)
    app.rs                  # EframeApp, event pump, tick/repaint policy, lifecycle
    router.rs               # Route enum, history/back stack, redirect rules
    platform/
      mod.rs                # traits: Storage, Audio, Notifications, QrScanner,
                            # AlarmScheduler, PushTransport, Insets, Haptics,
                            # OpenUrl, Lifecycle
      desktop/              # file storage, cpal/Opus backend, webcam QR, notifications
      android/              # JNI bridge, event channel into UI, headless sync entry,
                            # Android implementations
    ui/
      theme.rs              # extracted tokens -> egui Style/Visuals
      fonts.rs              # Inter + colored emoji, icon fonts/assets
      widgets/              # DaisyUI-like button/input/toggle/radio/range/modal/
                            # dropdown/card/table/alert/toast/tooltip/collapse/spinner
      custom/               # circular time sliders, color picker, date field,
                            # QR canvas, emoji picker, navbar gradient/animations
      screens/              # login, register, activate, welcome, alarms, play_alarm,
                            # admin, owner, reset_password, clueless
      overlays/             # settings, add/edit alarm, device modals, user/device
                            # menus, popovers, confirms, QR modals, task, toasts
  tests/                    # egui_kittest UI tests, goldens, reference screenshots

android/                    # Gradle project (Kotlin host + services + scanner Activity
                            # + FirebaseMessagingService + PushSyncWorker)
  build.sh                  # cargo-ndk + Gradle Android build
```

The core/UI split is required for opt-in push: Android's WorkManager worker
must sync state in a background process without initializing eframe, wgpu, or
any window. `untamo-egui` re-exports/exposes a minimal JNI entry
(`nativeSyncFromPush`) that runs `untamo-core`'s sync engine headlessly; the UI
reads the updated snapshot on resume (or receives an event if running).

Server/deployment additions outside `native-gui/`:

```text
deploy/autopush/            # external autopush-rs configuration/ops notes (integrated FCM is default)
backend/src/services/push.rs         # VAPID signing, endpoint POST, coalescing/retry worker
backend/src/http/handlers/push.rs    # /api/push/config + subscription routes
backend/database/migrations/...      # push_subscriptions table + cleanup
```

### Runtime model

- `untamo-core` owns `AppState`, API/WS, persistence, domain logic, and the
  sync engine; `untamo-egui` renders it. No blocking I/O in `ui()`.
- Tokio runtime runs HTTP, WebSockets, token refresh, timers, audio, and push
  registration work. Background work sends typed `AppEvent`s through a
  bounded channel; UI drains events at start of each frame. Background tasks
  call `egui::Context::request_repaint()`.
- The headless Android push worker (inside `untamo-core`) and the UI process
  can share the same state snapshot. Guard all persistence with a file lock
  and atomic temp-file+rename writes; the UI reloads the snapshot on resume
  and on an in-process sync notification to avoid clobbering worker updates.
- Do not render idle at 60 fps. Request repaint at the next meaningful deadline
  (alarm countdown, token refresh, admin countdown, card timer) or 1 s when a
  visible clock/countdown needs it; animate only active effects (logo, ringing
  clock, alarm message).
- Storage saves are debounced and atomic. Flush on pause/exit (`on_exit` /
  Android lifecycle pause) and reload on resume.
- Single modal/popover state machine in UI state with explicit z-order
  (alarm colours 1010, save scheme 1020, task 1000, toasts 9999) matching TS.
- Closing a modal via backdrop, Escape, or Android Back restores the previous
  state; Back closes topmost modal/popover, then walks route history, then
  backgrounds/exits the app.

### Dependency shortlist (verify exact versions at implementation time)

- `eframe` (`wgpu`, `default_fonts`, `android-game-activity` on Android,
  desktop windowing/accessibility/clipboard/links on desktop), `egui`,
  `egui_extras` (`svg`, `image`), `egui_kittest` (`snapshot`, `wgpu`),
  `image`, `qrcode`, `resvg` (via egui_extras).
- `tokio`, `reqwest` with **rustls** (avoid OpenSSL cross-compile pain),
  `tokio-tungstenite` with rustls, `futures-util`, `serde`, `serde_json`,
  `chrono` (local timezone), `sha2`, `hex`, `rand`/`getrandom`, `tracing`,
  `tracing-subscriber`; `android_logger`/tracing layer on Android.
- Desktop audio: `cpal` + Ogg Opus decoder (evaluate `symphonia` Opus support
  or `opus`/`ogg` crates; test the actual `.opus` files).
- Desktop QR: webcam capture (`nokhwa`/V4L2) + `rqrr`.
- Android: Kotlin bridge, CameraX + Rust `rqrr` barcode scanning, Media3 ExoPlayer,
  WorkManager, AndroidX GameActivity, Firebase Messaging
  (`com.google.firebase:firebase-messaging`) + Google Services Gradle plugin.
- `untamo-core`: `reqwest` (rustls), `tokio`, `tokio-tungstenite` (rustls),
  `serde`, `chrono`, `sha2`, `uuid`, `base64`; no eframe/egui dependency.
- `backend` push sender: `p256`/`ecdsa` + `jsonwebtoken` (or equivalent
  ES256 implementation) for VAPID, existing `reqwest`/`tokio` for delivery.
- Do **not** use `eframe`'s `glow` renderer (`eframe/glow`) or `egui_glow`, or
  add an OpenSSL dependency to the egui workspace (autopush-rs is a separate
  prebuilt service). wgpu's Android-only GLES fallback feature may pull the
  `glow` crate transitively inside `wgpu-hal`; rendering stays on wgpu.

### Shared data contract

DTOs mirror backend JSON exactly (camelCase where backend uses it):
`UserInfo`, `Device`, `Alarm`, `WebColors`/`CardColors`, `OwnerSettings`,
auth responses, WS messages (`alarmAdd/Delete/Edit`, `deviceAdd/Delete/Edit`,
`userEdit`, `webColors`). Unknown/missing optional fields must deserialize
leniently where the TS app tolerates them. Auth headers remain `token` and
`adminToken`.

### Persistence

Persist the equivalent of `stores/store.ts` partialize plus `ui-theme`:
alarms, devices, viewableDevices, currentDevice, token/wsToken/wsPair/expire/
tokenTime/signedIn/user, server address + derived WS URLs, settings (nav,
height/mt/mb, clock24, closeTask, snoozePress, isLight, volume,
notificationType, theme, cardColors, webColors), emoji data (or cache), admin
state only as TS does (admin token/time are not in partialize; do not persist
them), and audio files in an `audio/` cache. Use a versioned
`egui_state.json` in the app data dir (`filesDir` on Android), never the web
`localStorage` file. Consider Keystore-backed encryption of token fields on
Android as a hardening task.

Push-specific local state (Android, opt-in, stored on-device and never in the
web store): `enabled`, `provider` (`autopush`), `endpointBase`, `appId`,
`vapidPublicKey`, `uaid`, `channelID`, `endpoint`, `secret` (bridge
registration secret needed for token updates/check-in/unregister), FCM token,
`last_checkin`, `last_push_sync`, and pending-cleanup flags. Store the
autopush `secret` and session token encrypted with Android Keystore-backed
storage; never log them.

---

### Opt-in autopush-rs push architecture

```text
Android app (opt-in)                     backend (Application Server)
  │ 1. GET /api/push/config                │
  │ 2. FCM token via Firebase Messaging    │
  │ 3. POST autopush /v1/fcm/{app_id}/     │
  │      registration {token,key}          │
  │ 4. POST /api/push/subscription  ──────►│ push_subscriptions (per user+session)
  │                                        │
  │                                        │ mutation (alarm/device/user/colors)
  │                                        │  └─► existing WS broadcast + push wake
  │                                        ▼
  │                          autopush-rs autoendpoint
  │                          POST /wpush/v2/<token>
  │                          Authorization: vapid t=JWT,k=pub
  │                          TTL: 300, Topic: untamo-sync, empty body
  │                                        │
  │                          autopush-rs autoconnect + Redis/Valkey
  │                                        │ FCM bridge
  │ 5. FirebaseMessagingService ◄──────────┘ (data: { chid })
  │ 6. WorkManager unique job → nativeSyncFromPush() (untamo-core, no UI)
  │ 7. GET /api/update, /api/alarms, /api/devices, /api/web-colors (token)
  │ 8. atomic snapshot update + reschedule Android AlarmManager
  │ 9. notify running egui UI / reload on resume
```

**Autopush-rs deployment (`deploy/autopush/`)**

- Pin a tested `mozilla-services/autopush-rs` commit/release (current upstream
  requires Rust 1.100.0; our toolchain matches). Run `autoendpoint` and
  `autoconnect` with `--no-default-features --features redis` against
  Redis/Valkey for a small self-hosted deployment (upstream docs consider this
  acceptable for personal/small ~1k-user setups; Bigtable is Mozilla's
  production backend). Pin images/build args; MPL-2.0 license applies to any
  patches/fork.
- Generate persistent `AUTOCONNECT__CRYPTO_KEY`, `AUTOEND__CRYPTO_KEYS`, and
  `AUTOEND__AUTH_KEYS` (`make gen-key`/`autokey`); keep them out of git and
  keep them stable across restarts or all subscriptions break.
- Configure public TLS URLs on a reverse proxy:
  - autoendpoint: `AUTOEND__ENDPOINT_URL=https://push.example.com`,
    `AUTOEND__HOST=0.0.0.0`, internal port 8082 → public 443.
  - autoconnect: `AUTOCONNECT__ENDPOINT_SCHEME=https`,
    `AUTOCONNECT__ENDPOINT_HOSTNAME=push.example.com`,
    `AUTOCONNECT__ENDPOINT_PORT=443`; expose its WSS endpoint on a separate
    hostname/port (for health/direct protocol tests; not used by Android FCM
    path), keep router port 8081 private.
  - Firebase service-account JSON mounted as a secret and referenced by
    `AUTOEND__FCM__SERVER_CREDENTIALS` keyed by our chosen `app_id` (e.g.
    `untamo`); this is the server credential, **not** `google-services.json`.
  - Health endpoints `/health` (autoendpoint/autoconnect); no public metrics
    or router port.
- Upstream's FCM v1 client sends data-only messages without an explicit
  `android.priority`; verify wake latency in Doze during the spike. If normal
  priority makes sync cues unreliable, keep a pinned minimal patch setting
  `priority: "high"` (upstream PR preferred) with MPL notice; still treat push
  as a hint, not a guaranteed real-time trigger.

**backend additions (all disabled unless `AUTOPUSH_ENABLED=true`)**

> **Status: implemented in `backend/` (integrated FCM push server + external
> autopush-rs compatibility).** The config/env validation,
> `push_subscriptions` and `push_bridge_users`/`push_bridge_channels`
> migrations/models, session/account cleanup, `/api/push/config` +
> `/api/push/subscription` routes, VAPID ES256 config, coalescing debounce, and
> push triggers after WS-broadcast state mutations (alarms, devices, timers,
> user edits, web colors, active admin user edits) are in place.
> When `AUTOPUSH_FCM_CREDENTIALS` is set, `backend` also hosts the
> autopush-compatible bridge endpoints
> (`POST /v1/fcm/{app_id}/registration`,
> `PUT/GET/DELETE /v1/fcm/{app_id}/registration/{uaid}`) and delivers FCM HTTP
> v1 data-only `{"chid": ...}` messages using a service-account OAuth2 JWT
> (RS256), pruning invalid tokens and expiring idle registrations after 60
> days. Leaving credentials empty preserves external autopush-rs bodyless POST
> delivery with VAPID ES256 JWT/TTL/Topic. Rust unit/integration tests use fake
> FCM/autopush HTTP endpoints; real Firebase smoke still needs real service
> account credentials and `google-services.json`.

- Environment/config (suggested names; add to `.env.example`, no secrets
  committed): `AUTOPUSH_ENABLED`, `AUTOPUSH_ENDPOINT_URL` (public origin used
  as VAPID `aud`), `AUTOPUSH_APP_ID` (path segment matching autoendpoint FCM
  credentials key), `AUTOPUSH_VAPID_PUBLIC_KEY` (base64url uncompressed
  P-256), `AUTOPUSH_VAPID_PRIVATE_KEY`, `AUTOPUSH_VAPID_SUBJECT`
  (`mailto:`/`https://`), optional `AUTOPUSH_PUSH_TTL_SECONDS` (default 300).
  Integrated push server additions: `AUTOPUSH_FCM_CREDENTIALS` (raw service
  account JSON, path to JSON, or autopush-rs-style app_id → credential map;
  alias `AUTOEND__FCM__SERVER_CREDENTIALS`), `AUTOPUSH_FCM_BASE_URL` (default
  `https://fcm.googleapis.com`), `AUTOPUSH_FCM_REGISTRATION_TTL_DAYS`
  (default 60).
- `GET /api/push/config` (session auth): returns `{enabled:false}` unless all
  required settings are valid; otherwise `{enabled:true, provider:"autopush",
  endpointBase, appId, vapidPublicKey}`. Never expose private key or FCM
  credentials.
- `push_subscriptions` table (migration): `id`, `user_id`, `session_id`,
  `provider`, `transport` (`fcm`), `endpoint`, `uaid`, `channel_id`,
  `created_at`, `last_success_at`, `failure_count`. Index by user/session.
  Delete rows when a session logs out/is pruned; validate/cleanup orphan rows
  in the existing cleanup tick.
- `POST /api/push/subscription` (session auth): accepts
  `{provider:"autopush", transport:"fcm", endpoint, uaid, channelID}` and
  upserts for the current session. **Validate** `endpoint` is HTTPS and starts
  with the configured `AUTOPUSH_ENDPOINT_URL` origin + `/wpush/v2/` (avoid
  SSRF from client-supplied URLs), and `uaid`/`channelID` are UUIDs. Do not
  accept or store the bridge registration `secret` (it stays on the device).
- `DELETE /api/push/subscription` (session auth): removes subscription(s) for
  the current session. Logout also removes them server-side.
- Push trigger: after each successful state mutation that already broadcasts
  to the user's WebSockets (alarm add/edit/delete/snooze, device add/edit/
  delete, user edit, web colors; plus any account-state changes worth a
  refresh), enqueue a wake-up push for that user's subscriptions **excluding
  the originating session's subscription(s)**. Coalesce bursts per
  user/subscription (short debounce) and deliver asynchronously in a
  background task/queue so API responses never block on autoendpoint.
- Delivery request: `POST {endpoint}` with headers `TTL: <ttl>`,
  `Topic: untamo-sync` (URL-safe ≤32 chars; autoendpoint replaces pending
  same-topic messages), `Authorization: vapid t=<ES256 JWT>, k=<public key>`;
  empty body (no `Content-Encoding`, no payload). JWT: `alg=ES256`,
  `aud=<AUTOPUSH_ENDPOINT_URL origin>`, `sub=<AUTOPUSH_VAPID_SUBJECT>`,
  `exp<=now+24h` (use ~12h; upstream rejects expirations >24h). Confirm
  exact header form/audience against the pinned autopush-rs version in M0.
- Response handling: 201 = delivered/enqueued; 404/410 = prune subscription;
  400/401/403 = configuration/VAPID error (log once, alert in health/logs, do
  not hot-loop); 429/5xx/network = bounded retry with backoff (and skip if
  subscription was removed). Redirects disabled.
- Note: autopush accepts content-free Web Push (TTL only). We intentionally
  send no encrypted payload in v1; the app pulls `/api/update` over TLS. This
  avoids implementing RFC 8291 decryption, stays far under the 4096-byte FCM
  data limit, and prevents stale/out-of-order push data.

**Android client additions**

> **Status: implemented in `core`, `untamo-egui` Android JNI
> bridge, and `android` Kotlin/WorkManager/FCM.** Opt-in UI, Keystore-backed
> bridge registration/update/keepalive/cleanup, bodyless receive validation,
> headless `nativeSyncFromPush`, and fallback/unavailable/error states are in
> place and compile/test on the emulator. Real FCM delivery + autopush-rs stack
> smoke still needs a real `google-services.json`, Firebase project, and
> deployment (checked-in placeholder deliberately yields FCM unavailable/error).

- Generate (`p256` crate or equivalent) and keep a subscription key pair/auth
  secret only if/when encrypted payloads are added; v1 does not need them
  because pushes are bodyless. Registration nevertheless passes `key:
  vapidPublicKey` so the autoendpoint token is v2 and bound to our VAPID key.
- FCM bridge registration: `POST {endpointBase}/v1/fcm/{appId}/registration`
  JSON `{"token": fcmToken, "key": vapidPublicKey}` → `{uaid, channelID,
  endpoint, secret}`. Store the response securely and register
  `{endpoint, uaid, channelID}` with backend. If the backend registration
  fails after autopush succeeded, best-effort `DELETE` the autopush UAID.
- Token refresh (`onNewToken`): `PUT {endpointBase}/v1/fcm/{appId}/registration/{uaid}`
  with `Authorization: Bearer {secret}` and `{"token": newToken}`; on
  404/410/401 re-register from scratch and update backend.
- Daily keepalive: WorkManager periodic (24h) `GET
  {endpointBase}/v1/fcm/{appId}/registration/{uaid}` with Bearer secret to
  reset autopush's 60-day router TTL; 404/410 triggers re-registration.
- Incoming push: `FirebaseMessagingService.onMessageReceived` validates
  `chid` matches saved `channelID`; bodyless wake cues have no `body` (if
  present, ignore until payload support is designed). Enqueue unique
  WorkManager work (`untamo-push-sync`, network constraint, KEEP/REPLACE) that
  calls `nativeSyncFromPush()`; running UI is notified to refresh.
- Disable/logout/clear-settings: remove backend subscription, best-effort
  `DELETE {endpointBase}/v1/fcm/{appId}/registration/{uaid}` with Bearer
  secret, cancel push workers, wipe stored push state; queue cleanup retry if
  offline.
- Server capability unavailable or FCM/Google Play services missing: keep the
  toggle disabled with explanatory text; WorkManager periodic/manual sync and
  local alarm snapshot remain active. Push sync is additive, never a
  prerequisite for alarms or the rest of the app.

---

## 4. Feature parity checklist (desktop/UI contract)

Each item must match TS labels, copy, colours, spacing, validation, toast
text, routes, and disabled states. Record any deliberate divergence in
`docs/PARITY.md`.

### App shell and navigation

- [ ] Root layout: full-height background, centred content area, minimum
      desktop window 410×600, default navbar height 56, top/bottom padding
      derived from settings.
- [ ] Fixed navbar with radial blue gradient; logo (clock SVG) animates
      `LogoClock` for 2 s on hover/touch/click; logo click toggles Settings.
- [ ] Brand "Untamo" visible on desktop and on Android only in landscape
      (`showBrandText = (isMobile && landscape) || !isMobile`); logo stays at
      `navHeight * 0.9`.
- [ ] Dynamic nav items:
  - Not valid: `LogIn`/`Register` (toggles on Login page), `Server Location`
    (mobile: `Server`), `About`.
  - Valid: `Alarms`, `Devices` (opens Device Options), avatar initials.
  - Activation pending: only avatar/user action.
  - Admin active: `Admin` link in error colour with `mm:ss` countdown,
    arrow indicator, and Admin Info popover on click.
- [ ] Admin expiry timer clears admin state and redirects `/admin` → `/alarms`.
- [ ] Avatar circle uses primary colours, initials from `screenName` (first
      chars of space-separated words, max 2, uppercase, `?` if empty), sizes
      scale with navbar height (18/24/32/40/48 px thresholds).
- [ ] Navigation redirects: invalid → LogIn; valid without device → Welcome;
      valid with device → Alarms; login success → Welcome → Alarms if device
      already selected; activation → Activate; admin login success → Admin.
- [ ] Routes and history behave like TS; unknown path → LogIn fallback;
      `/clueless` renders its exact text.
- [ ] Toasts: top-right stack, types success/error/warning/info, title +
      optional description, auto-dismiss 4000 ms, manual ✕, z-index 9999.
- [x] `notification()` semantics: honour NotificationType None; OS
      notification for Desktop/Both; toast for Toast/Both or when native
      notification unavailable. Android labels Desktop as "System" and maps it
      to a native notification on the `untamo_notifications` channel (native
      notifications are not tied to HTTPS).
- [ ] Reduced motion / animation and DPI scale handling; mobile layout when
      Android or window is phone-sized/portrait.

### Authentication and session

- [ ] LogIn: email regex and password > 5 chars gate submit; request
      `POST /login`; store token/wsToken/wsPair/expire/user; schedule token
      refresh; store web colours; initialize audio cache and fetch audio list;
      loading spinner while validating; error toast "Log In Failed".
- [ ] Session validation: `GET /api/is-session-valid`; 401 → NotValid, network
      error → Unknown; App's 5 s startup validation plus store daemon polling
      (first ~600 ms, then 30 s while Unknown); "Session is valid/invalid..."
      toasts as in TS.
- [ ] Token refresh: `GET /api/refresh-token`; refresh scheduler at
      2 days + random ≤ 2 h; manual "Check & Refresh Session" in User Menu;
      update token/ws tokens and reconnect action socket; update state after
      refresh; handle failure toast "Failed to update token.".
- [ ] Register: first/last optional, email, password, confirm password;
      password strength via `/register-check` WebSocket with 200 ms debounce
      once password > 4 and email > 3; send `{firstName,lastName,email,password,question}`
      including hidden honeypot `question`; gate Register on `formPass`,
      password match, length > 5; POST `/register`; clear form, toast, go to
      LogIn, disconnect register socket. Show real error on non-2xx (do not
      copy fetch's silent success bug).
- [ ] Activate: fetch `/api/activation-captcha` PNG with session token;
      compute SHA-512 hex and use chars `[5..9]` as captcha, matching TS
      `captchaSum.substring(5,9)`; fetch image bytes but no user captcha input
      (TS does not render one); POST `/api/activate-account`
      `{verification, captcha, accepted: true}`; on success mark active,
      session Valid, init/fetch audio, update state, toast "Account activated";
      failure toast.
- [ ] Forgot Password modal → `PUT /forgot-password/{email}`; Reset Password
      page validates email, reset token, password > 5, confirm match; POST
      `/reset-password`; success toast + LogIn redirect; Back to LogIn.
- [ ] Resend Activation modal → `PUT /resend-activation/{email}`.
- [ ] Log Out modal → POST `/logout`, clear devices/alarms/admin/timeouts,
      delete audio cache, clear session fields/store, stop sockets, status
      NotValid, toast.
- [ ] Clear Settings (Log Out) confirm: logs out, wipes persisted state/theme/
      audio cache, resets to clean first-run state (equivalent of TS
      `localStorage.clear()` + reload), keeps server running.

### Server, QR, devices

- [ ] Server Location modal: edit base address, Test (`GET /ping`) toast,
      Apply recomputes `wsAction`/`wsRegister` (`ws://`/`wss://`) and persists.
      Desktop default `http://localhost:3001`; Android default must be
      user-editable/QR-provided (not device localhost); document LAN/emulator
      addresses (`10.0.2.2` for AVD).
- [x] QR Login modal: Activate Camera starts the shared `camera-rs` scanner
      with live egui preview; scans JSON `{token, server}`; stop scanner, set
      server, POST `/qr-login {qrToken}`; handle active=false as Activate;
      failure toast and NotValid; cancel/close/backdrop stops and releases the
      camera; clear error for missing camera/permission; manual token/JSON
      fallback retained.
- [ ] Android host: request runtime CAMERA permission (and declare camera
      hardware optional) before activating the shared scanner; handle denial
      and no-camera devices with inline error/toast.
- [ ] Pair device dialog (from Device Options): while open, fetch
      `GET /api/qr-token`, refresh every 15 s, render 228×228 QR of
      `{"token": qrKey, "server": address}`; clear timer on close.
- [ ] qrcode rendering uses a pure Rust QR crate; QR logos/icons do not
      obstruct scanning.
- [ ] Emoji picker on alarm label and device name appends native emoji to the
      text; load same `/assets/emoji-data.json` categories/skins; egui 0.38
      coloured emoji rendering works on desktop and Android.
- [ ] Emoji/device icons and device type menu include all six types:
      Browser, IoT, Phone, Tablet, Desktop, Other.
- [ ] Welcome: greeting `Welcome, <screenName>!`; divider; 24 h / 12 h radio;
      device selector if devices exist or "Add a device" button; selecting a
      device makes it current, routes Alarms; Add Device modal supports name,
      emoji picker, type menu, wheel/keyboard optional; validate non-empty and
      unique name; first device auto-selected; toast messages match TS.
- [ ] Device Options modal table: Show checkbox (viewableDevices), current
      device radio, edit, delete, "Pair a device (QR code)", "Add a device".
      Viewable devices feed alarm list filtering. Deleting current device
      clears it (Welcome redirect); deleting non-current updates lists.
- [ ] Device Edit modal: prefill, disable Edit until changed, validate unique
      non-empty name, PUT `/api/device/{id}`, update list, toast.
- [ ] Device Delete confirm: exact title with device name, Cancel/Delete,
      DELETE `/api/device/{id}`, clear state, toast on failure.
- [ ] Device icons rendered inline per type (Lucide equivalents).

### Alarms: list, editor, scheduling

- [ ] Port `calcAlarmTime.ts`, `stringifyDate-Time.ts`, alarm normalisation
      logic 1:1. Add fixture tests comparing against outputs generated from
      the TS implementation (including weekly bitmask, DST boundary dates,
      snooze window, once/yearly dates).
- [ ] Weekday bits: Monday=bit0 … Sunday=bit6; display ranges with `-`
      (e.g. `Monday-Wednesday`) exactly as TS `dayContinuationDays`.
- [ ] Alarm list shows union of alarms assigned to any `viewableDevices`
      entry, deduplicated, sorted by next trigger timestamp buckets; card
      background from `cardColors` keyed by sorted list index (inactive wins;
      even/odd alternate as TS). `id=alarmCardContainer-${index}` optional for
      tests.
- [ ] Card content: `Occurrence: Label`, 12/24h time, Device names, weekday
      or date block: Weekly → weekday ranges; Once/Yearly → `YYYY-MM-DD` +
      weekday; Daily → all weekdays. Hover reveals timing countdown
      `(N days HH:MM:SS)` updating ~500 ms and action row: Edit button,
      Active toggle, Delete button. Stale hover/timer clears on leave.
      Mobile/touch: tap toggles the same action row; no hover dependency.
- [ ] Add Alarm button: circular `+`, fixed bottom near container edge, colour
      follows light/dark, opens Add modal with TS defaults (Weekly, today's
      weekday, "Alarm", now+2 h, current device, tune `rooster`, active true,
      snooze `[0]`, dialog state reset behaviour from `alarmStates.ts`).
- [ ] Add/Edit Alarm modal: header, close, AlarmSelector, Cancel + Save.
      Validation: at least one device; Weekly requires at least one weekday;
      toasts "No devices set"/"No weekdays set". Save normalisation: Weekly
      clears date; Daily clears date and weekdays; Once/Yearly clears weekdays;
      set fingerprint/modified/snooze; POST/PUT `/api/alarm`; offline fallback
      creates/updates `...OFFLINE` alarm and shows TS offline toast.
- [ ] Alarm fields: label + emoji button/picker; time display opens clock
      modal; alarm type menu (Once/Daily/Weekly/Yearly); Date selector for
      Once/Yearly with `YYYY-MM-DD`; weekday buttons Mon..Sun (green active,
      grey inactive); device checkbox table (name + type); Active toggle;
      Closing Task toggle; tune chooser (list with Play/Stop preview,
      selected tune, refresh button, fallback rooster).
- [ ] Time selector: large 170×70 bordered field, `HH:MM`, AM/PM indicator in
      12 h mode, click opens ClockWindow. ClockWindow has two CircularSlider
      controls (hours 0–24, minutes 0–60) with green/blue arcs, up/down arrow
      buttons, big hours/minutes, colon, AM/PM in 12 h mode, OK/Cancel and
      backdrop click; port mouse-wheel time adjustments and wheel selection on
      type/tune menus (optional on touch).
- [ ] Edit Alarm: loads alarm into dialog state, allows all edits, PUT
      `/api/alarm/{id}`; offline fallback sets `offline: true` and toast.
- [ ] Delete Alarm confirm: title with occurrence/time/device count, OK/Cancel,
      DELETE `/api/alarm/{id}`; toast messages.
- [ ] Active toggle in card: optimistic flip + PUT; on failure mark offline,
      toast; offline alarms sync when online via `postOfflineAlarms` logic.
- [ ] `/api/update` + `/api/alarms` + `/api/devices` prefetch/sync equivalent:
      dedupe by id, resolve offline edits by `modified` vs server, remove
      deleted server alarms except local offline handling; toasts match TS.
- [ ] AlarmPop from navbar: positioned under/near Alarms link (above nav when
      bottom), title `Alarms for <user> on <device>`, Coming Up time/edit,
      Reset Snooze when applicable, Turn off Sound while playing, footer
      "No alarms for this device" or time-left text, Add an Alarm button.
- [ ] AlarmWatcher: filters active alarms assigned to currentDevice; picks
      earliest `timeToNextAlarm`; schedules navigation to PlayAlarm; clears
      when current alarm disabled/deleted/reassigned; reschedules on alarms,
      device change, clock jump (`compareTime`: >6 s jump clears timeouts and
      reloads alarm list), and background resume. Snooze rule from
      `timeToNextAlarm` (5 min after latest snooze within 30 min window) ports
      exactly.
- [ ] AlarmPop/timing display updates refresh without busy-looping; Android
      background scheduler mirrors the same next-alarm computation (see §6).

### Alarm firing and task

- [ ] PlayAlarm screen: large red animated label + time in parentheses,
      instruction text, circular gradient clock button (35% of min window
      dimension), Turn alarm OFF toggle.
- [ ] Audio starts looping selected alarm tune after route is active; volume
      uses settings volume; stop audio when leaving screen; disable repeated
      play while already ringing; entry resets task launch mode.
- [ ] Snooze by press-holding clock ≥ `snoozePress` ms (mouse + touch);
      quick click ignored; release handler mirrors TS.
- [ ] Turn OFF: if policy is Obey with `alarm.closeTask` or Force → show Task
      modal; else reset snooze, clear timers, navigate Alarms after ~100 ms.
- [ ] Task modal: "Solve this", KaTeX-style arithmetic (`a \cdot b`, `a + b`,
      `a - b`, a/b random 0..19), centered number input; changes evaluated on
      input: correct → "Correct", 400 ms later closes and triggers TurnOff
      (reset snooze + go Alarms); wrong → "Wrong"; Brain Freeze button
      press-hold ≥ snoozePress ms snoozes and closes task.
- [ ] Snooze action: filter old snoozes >1 h (as TS `snoozer`), append now,
      set fingerprint/modified, PUT alarm (or offline), clear running alarm +
      timers, stop audio, navigate Alarms, set `snoozeIt=false`.
- [ ] Reset snooze: `[0]`, fingerprint/modified, PUT (offline on failure).
- [ ] Port `locationChecker` (`loopPlayBegins`/`snoozeIt`) semantics. Note:
      current TS never calls `setLoopPlayBegins` outside reset, so the 5-minute
      auto-snooze path is effectively dormant; decide in `PARITY.md` whether
      to preserve that or wire an explicit ring-start timestamp to activate
      the intended 5-minute auto-snooze (recommended for Android background
      alarms). Also stop audio when landing on Alarms and keep snoozeIt state
      consistent on leaving PlayAlarm.
- [ ] Alarm edit via WS while playing: stop audio and navigate Alarms if the
      edited alarm is current; only when current path is PlayAlarm.
- [ ] Audio list preview in AlarmTune: play once (no loop) with Play/Stop
      button; stop before switching tune; disable preview if tune missing.
- [ ] Animate label scale (6 s loop) and clock rotation (1 s loop) matching
      CSS keyframes; pause animations when screen inactive / reduced motion.

### Settings, theme, profile

- [ ] Settings modal opened by logo; columns/rows and exact labels: Color
      Mode, Toolbar Position, Panel Size, Alarm Colors, Time Format, Press
      time for snooze (ms), Alarm volume, Close Task, Clear Settings (Log Out),
      Notification. Close ✕/backdrop. Dialog size `+`/`-` (0..max = sm/md/lg,
      clamped to 0 under 745 px height, 1 under 920 px, mobile max 1) adjusts
      row density/text sizes as TS. On Android only, append the opt-in
      "Background sync (Autopush)" section described below; desktop layout
      remains identical to TS.
- [ ] Color Mode System/Light/Dark: persist separately (`ui-theme`); follow
      OS theme in System mode and update live when OS theme changes; on any
      user theme change show "Color Mode Change" modal asking to change alarm
      colors: Cancel, Load Theme menu, Default (sets light/dark default card
      colors based on current mode). Do not show on initial load. Align
      `theme` vs `isLight`/`colorMode` state so controls are consistent with
      TS behaviour.
- [ ] Toolbar Position Top/Bottom swaps margins `mt`/`mb` and navbar position.
- [ ] Panel Size slider 25–80 updates nav height and corresponding top/bottom
      margin; avatar size follows height thresholds.
- [ ] Alarm colours modal: HTML-hex colour picker, target buttons
      Odd/Even/Inactive/Background with active ring, Default; Save Theme opens
      Save Color Scheme modal (name <20 chars, not Light/Dark, disabled when
      invalid, overwrite warning + button label/colour); Load Theme menu lists
      webColors, can delete non-Light/Dark entries, calls loadColorScheme and
      sets cardColors; web colors loaded from `/api/web-colors` merged over
      defaults; changes POST custom schemes only (exclude Light/Dark), toast
      on failure.
- [ ] Sliders: Press time 3–800 ms with ticks 3/200/400/600/800 and hover
      tooltip; Alarm volume 0–1 step 0.01; panel size step 1; live updates.
- [ ] Close Task menu: obey/ignore/force with capitalization and wheel
      support; Notification menu: desktop/toast/both/none.
- [ ] Profile (avatar → User Actions): Edit Profile, Admin Log In (admin
      only), Log Out, Check & Refresh Session, About Untamo. Modal styles and
      close/backdrop match.
- [ ] Edit Profile: Profile name, First Name, Last Name, E-mail, Current
      Password, collapsible Change Password with New/Confirm; validation as TS
      (current password length when set, new >5 and matching and differs from
      current); PUT `/api/edit-user/{email}` with form fields minus confirm,
      include `changePassword` only when toggled; success toast + local user
      update; failure toast with server message. Port actual field-name bug
      check (TS input name is `user` while state key is `email` — keep
      behaviour unless fixing changes response shape; verify with backend).
- [ ] About modal exact text/OK/close. Admin section below.

### Audio

- [ ] On login/activation: seed `rooster` from bundled/local resource,
      `GET /audio-resources/resource_list.json`, download each missing
      `/audio-resources/{name}.opus` with token, cache to disk, populate
      `tracks`; failures → toast (excluding silently handled cases).
- [ ] Backend files are Ogg Opus (stereo 44.1 kHz). Verify decoder on desktop
      and Android; loop, volume, instant stop, preview-once vs alarm-loop.
- [ ] Playback state `plays` drives navbar Play icon and AlarmPop "Turn off
      Sound"; fallback to `rooster` if selected tune unavailable.
- [ ] Logout/clear settings removes cached audio files.
- [ ] Audio focus/interruptions on Android respect/duck/pause per platform
      rules while keeping alarm usability (see §6).

### WebSocket sync and daemons

- [ ] Action socket: connect `wsAction/{wsToken}` only when session valid and
      not Activate; on open wait ~1 s, send raw `wsPair` (must match backend
      pairing text exactly), then trigger `updateState()`/alarms sync; send `.`
      on every received message and on heartbeat/check; reconnect check every
      15 s if closed/not open; graceful disconnect on logout/token refresh.
- [ ] Handle broadcasts: `alarmAdd`, `alarmDelete`, `alarmEdit` (stop audio +
      navigate Alarms if currently playing edited alarm), `deviceAdd` (also
      add to viewableDevices), `deviceDelete` (remove device/viewable), 
      `deviceEdit`, `userEdit` (replace user state), `webColors` (merge over
      defaults), unknown ignored. Malformed message closes/reset connection
      like TS listener catch.
- [ ] Never rely on own-session broadcasts: backend excludes originating
      `wsToken`; apply local state changes optimistically after successful
      REST calls and test cross-session broadcasts with two logins.
- [ ] Register-check socket: connect only while on Register route, debounce
      send, disconnect when leaving; expose response `formPass` and details.
- [ ] Refresh token updates WS credentials and reconnects.
- [ ] Location/timer daemons: replace busy 330 ms loop with scheduled checks
      at required deadlines; still perform audio-stop on Alarms, register
      socket lifecycle, loopPlayBegins/auto-snooze check (see PlayAlarm note),
      and clock-jump resync (every 5 s check; >6 s jump clears timeouts and
      reloads alarms).
- [ ] Admin 10-minute countdown ticker; QR 15 s refresh ticker; alarm countdown
      ticker.

### Android-only extension: opt-in push sync controls

These are intentional additions outside the TS 1:1 surface, visible only on
Android when logged in (record in `PARITY.md`).

- [ ] Settings row/section "Background sync" with short explanation: uses
      self-hosted Mozilla autopush-rs via Google FCM to refresh alarms/devices
      in the background; push contains no alarm data; disabled by default.
- [ ] States: `Unavailable` (server `/api/push/config` disabled, no Google
      Play services, no FCM token, or build without Firebase), `Off`
      (Enable button), `Enabling…` (registering), `On` (last synced time,
      Disable), `Error` (retry + message). Toggle is disabled while not logged
      in / session invalid.
- [ ] Enabling performs the bridge registration + backend subscription
      flow; failure cleans up partial autopush registration and leaves opt-in
      off with a clear error toast/message.
- [ ] Disabling/unregistering confirms action, removes backend subscription
      and autopush UAID, wipes stored push state, stops push workers, and
      leaves local alarms/snapshot working.
- [ ] Push-triggered headless sync updates alarms/devices/user/webColors and
      reschedules Android alarms; foreground UI reflects changes without
      requiring app restart.
- [ ] If session expires while syncing (401): mark session invalid, cancel
      scheduled push-driven alarms / show "Session expired — open Untamo"
      notification (if notification permission granted), clean up push
      subscription, and route to LogIn on next open.

### Admin and owner

- [ ] Admin Log In modal: password field, Apply sends `POST /api/admin` with
      user session token; receives `{adminToken, time}`; toast "Admin rights
      granted"/failure; store password clear; adminNavigate only on success;
      time is server-provided expiry (countdown).
- [ ] Admin page: guard requires valid session + unexpired admin time else
      redirect Alarms; "Update User List" GET `/admin/users` with adminToken;
      "Server Configuration (Owner Only)" enabled only for owner → `/owner`.
- [ ] User cards: ID, Email, Active toggle, Admin toggle, Delete button;
      toggles/delete disabled for owner and current user; each opens confirm
      modal with exact titles/messages/buttons; confirm calls PUT
      `/admin/user/{id}` `{active, admin}` or DELETE `/admin/user/{id}`,
      replaces `usersData` with returned list, toasts success/failure; Cancel
      closes without request.
- [ ] Admin Info popover: "End Admin Session" clears admin token/time and
      closes; admin timer expiry clears access and leaves Admin page.
- [ ] Owner page: owner-only guard (else Admin); load GET
      `/admin/owner-settings`; editable fields from backend `OwnerSettings`:
      read-only Turso database type/location/auth-configured summary,
      Email Address/Identity/Server/Port, email password,
      PlainAuth/Activate Automatically/Email Activation (disabled when auto),
      Session Length (Years/Months/Days/Hours/Minutes with -/+ steppers and
      conversions), Apply POSTs settings then returns Admin, Cancel returns
      Admin; show-password toggles; success/failure toasts.
- [x] Owner DB presentation adapted to Turso/libSQL: local and networked modes
      shown; Mongo-only fields removed.
- [ ] Ensure admin/owner screens work with long lists and narrow Android
      widths (scrollable modal/page, no clipped controls).

---

## 5. Milestones and TODOs

### M0 — Baselines and risk spikes (do first)

- [x] Run `old_experiments/front/` against a seeded `backend/` instance and capture a
      Puppeteer reference baseline under `native-gui/tests/reference/` with
      `capture.mjs`, `manifest.json`, and `README.md` (13 states: login,
      alarms, settings, device options, alarm editor, alarm colors, about,
      user menu, profile, add device, register across light/dark and
      desktop/mobile). [ ] Extend captures to remaining routes/modals/popovers/
      toasts/empty-error-offline states and 1440×900 / 844×390 viewports.
- [ ] Extract computed DaisyUI/Tailwind tokens (colours, font sizes, line
      heights, paddings, radii, shadows, button/input/toggle/range/modal
      dimensions) from the running TS app; write `native-gui/DESIGN_TOKENS.md`.
- [ ] Record API/WS transcript fixtures and `calcAlarmTime`/weekday/string
      fixtures from TS for parity tests.
- [ ] **wgpu Android spike:** build a minimal eframe 0.38 GameActivity app with
      `Renderer::Wgpu`, `WGPU_BACKEND=vulkan`, `cargo-ndk` + Gradle; install on
      emulator and one physical device; verify adapter selection, rotation,
      suspend/resume, IME input, insets, logs via `adb logcat`. Pin working
      Gradle/AGP/JDK/NDK versions.
- [ ] **Platform bridge spike:** JNI round-trip between Rust and Kotlin
      Activity; verify runtime CAMERA permission grant then the shared
      `camera-rs` Camera2 scanner previews/scans; a Media3 ExoPlayer foreground
      service plays downloaded Ogg Opus looped and stops; an exact alarm fires
      with screen off.
- [ ] **autopush-rs + FCM spike:** bring up a pinned local autopush-rs stack
      (`--no-default-features --features redis`, Redis/Valkey) behind local
      testing; create a throwaway Firebase Android project; register a test
      FCM token through `POST /v1/fcm/{app_id}/registration` with a generated
      VAPID P-256 public key; from a script send a bodyless Web Push (`TTL`,
      `Topic`, VAPID v2 header) and verify the Android `FirebaseMessagingService`
      receives `chid` while app is backgrounded. Measure Doze/background
      delivery latency, verify high-priority patch need, confirm 404/410
      behavior and that public Mozilla endpoints cannot be used with our app.
- [ ] Verify `cargo-ndk`, Android SDK/NDK env setup, Gradle wrapper, and
      autopush-rs build requirements (upstream MSRV 1.100.0) in scripts. Local
      SDK is under `~/Android/Sdk` (platforms 34–36, NDK 27–30, build-tools
      34–37); Android Rust targets are installed; set `ANDROID_HOME` /
      `ANDROID_NDK_ROOT` and choose a JDK compatible with the selected AGP.
- [ ] Create `docs/PARITY.md` and log every intentional divergence (including
      the Android-only push-sync controls).

### M1 — Crate, theme, widget kit, shell

- [ ] Scaffold the shared `core/` crate (`untamo-core`, headless,
      no egui/eframe/wgpu) and `native-gui/` (lib + desktop bin +
      Android `cdylib`), feature split, `.gitignore` adjustments (allow
      `native-gui/Cargo.lock`, ignore generated Android artifacts), `cargo fmt`/
      clippy config, CI skeleton.
- [ ] Desktop entry using wgpu renderer; window title/icon/min size; clean
      shutdown; `tracing` logging.
- [ ] Font pipeline: Inter (convert/track TTF/OTF or variable font asset),
      coloured emoji on desktop + Android (egui 0.38 font system; test
      emoji picker and label rendering), icon glyphs or embedded SVG.
- [ ] Asset embedding: clock logo, alarm clock, favicon, all Lucide icons
      exported by `old_experiments/front/src/ui/icons.ts`, inline SVG icons, bundled rooster
      audio.
- [ ] Theme module matching extracted light/dark tokens; system theme
      detection; background/card colours; typography scale.
- [ ] Widget kit parity: buttons (primary/neutral/ghost/outline/error/success/
      warning/info, sizes, circle/square, disabled), inputs with labels,
      toggle/checkbox/radio, sliders with tooltip, cards, tables (zebra),
      alerts, modal + backdrop, dropdown/portal menu with flip positioning,
      tooltip, spinner, collapse, toast host.
- [ ] Custom widgets: dual circular time sliders, hex colour picker, ISO date
      field, QR canvas, virtualized emoji picker, animated logo/clock/message.
- [ ] App shell + route/history + navbar + redirect state machine (static
      states first); `egui_kittest` smoke/snapshot test for shell.

### M2 — Data layer, state, auth/session flows

- [ ] Core API client (reqwest/rustls) for every existing endpoint in
      `backend` `routes/untamo.rs`; error model with status + message; no
      blocking on UI thread.
- [ ] Action and register-check WebSockets with reconnect/heartbeat/pairing;
      cross-session integration tests.
- [ ] Core `AppState` slices and locked/versioned/atomic JSON persistence
      (debounced, flush on lifecycle events), resumable `sync_engine` for
      foreground and headless use; audio disk cache; logout/reset flows.
- [ ] Domain modules + fixtures from M0 (`calcAlarmTime`, snooze, alarm form
      defaults/normalisation, formatting, settings conversions, validation).
- [ ] Auth UI/screens: LogIn, Register (+ strength socket), Activate
      (captcha SHA-512 slice), Forgot/Reset/Resend, session daemons, token
      refresh, LogOut, Clear Settings.
- [ ] Server Location modal with `/ping`; QR pairing dialog + QR login
      (desktop scanner stub/integration); device/emoji loading paths.
- [ ] Welcome, Device modals/menu, Device store CRUD + WS events.

### M3 — Desktop parity completion

- [ ] Alarms list/cards/sorting/colours/hover actions/timing; add/edit/delete;
      alarm popover; AlarmWatcher + scheduling.
- [ ] Alarm editor components: label + emoji picker, time picker, date field,
      weekday buttons, device checker, toggles, tune chooser/preview.
- [ ] Audio backend (desktop) + cache/seed/list/play/loop/volume/stop; verify
      Ogg Opus files decode on Linux (and Windows/macOS if targeted).
- [ ] PlayAlarm screen, snooze press-hold, Turn Off, Task modal math flow,
      closeTask policies, 5-min auto-snooze, WS-edit stop behaviour, animations.
- [ ] Settings, theme lifecycle + Color Mode Change prompt, Alarm Colors,
      Save/Load/Delete schemes, web colour sync, all sliders/menus.
- [ ] Edit Profile, User Menu, Logout, About, Clueless.
- [ ] Admin login/countdown/popover/user actions; Owner settings screen aligned
      to `backend` `OwnerSettings`.
- [ ] WS broadcasts across two sessions for every message type; offline alarm
      create/edit/sync flows; clock-jump resync.
- [ ] Desktop parity review against golden screenshots/test fixtures; fix all
      discrepancies and record accepted deviations.

### M4 — Android host bring-up and UI

- [x] Create `android/` Gradle project: Kotlin `MainActivity :
      GameActivity` loading `libuntamo_egui.so`, manifest, themes, launcher
      icons, Gradle wrapper 9.3.1/AGP 9.1.0, `cargo-ndk` integration script.
- [x] eframe Android entry (`android_main`) with `NativeOptions.android_app`,
      `Renderer::Wgpu`, `WGPU_BACKEND=vulkan`, paranoid-android tracing;
      `libuntamo_egui` builds as `rlib` + `cdylib`; no `glow` feature.
- [x] Basic edge-to-edge layout: status/nav/cutout/IME insets forwarded via
      JNI to Rust; nav/content margins and top toast offset respect safe areas;
      modals clamp to phone width. [ ] Remaining: IME animation polish.
- [!] Soft keyboard/IME: GameActivity text/selection/password bridge works
      (verified typed email/password and password dots); [ ] clipboard,
      IME done/next action wiring, and scroll-focused-input-into-view pending.
- [x] Touch input adaptation: tap alarm cards for actions, no hover-only
      controls, press-and-hold snooze, scrollable modals, responsive Device
      Options/Admin/Owner layouts (long names wrap, controls stretch/stack,
      touch-safe owner number fields), adequate hit targets while keeping
      visual sizes on desktop. Verified on API 35 x86_64 emulator.
- [x] Android Back: `OnBackPressedCallback` + `enableOnBackInvokedCallback`
      routes to Rust; closes top modal/popover → route history → background
      (`moveTaskToBack`). Predictive-back animation polish remains.
- [x] Lifecycle (partial): `configChanges` avoids recreation for rotation/
      resize, resume after background works without wgpu panics, state is
      persisted atomically under `filesDir`; [ ] rotation/theme recreation test
      and explicit pause flush review pending.
- [x] Network config: INTERNET + ACCESS_NETWORK_STATE; cleartext HTTP enabled
      (`usesCleartextTraffic=true`) for LAN servers; default Android server is
      `http://10.0.2.2:3001` for emulator; verified login/update/WS against
      host `backend`. [ ] Tighten to network security config + HTTPS warning.
- [x] Storage bridge: `AndroidApp::internal_data_path` → `files/untamo-egui/`
      state + audio cache; persistence verified across force-stop/restart;
      session token fields in `state.json` (`token`, `ws_token`, `ws_pair`) are
      encrypted with Android Keystore AES-GCM via `StateSecretBox`/`JNI_OnLoad`
      (legacy plaintext state is still read and falls back to plaintext if the
      codec is unavailable).
- [x] QR scanner: runtime `CAMERA` permission via
      `ActivityResultContracts.RequestPermission`; Android uses a native CameraX
      `PreviewView` overlay inside the QR login modal preview rect plus
      `ImageAnalysis` → Rust `qr_engine` JNI bridge (Y-plane + `rqrr`),
      with native `ScaleGestureDetector` pinch zoom and CameraX hardware zoom
      (preview-scale fallback when the camera reports no zoom range). Verified
      permission prompt, upright CameraX preview, pinch zoom, and end-to-end QR
      payload decode on emulator API 35 (virtual scene QR poster); manual
      token/JSON fallback remains. [ ] QR payload scan on physical device.
- [x] First Android internal build runs parity UI (except native audio/
      background services) against `backend` on x86_64 API 35 emulator.

### M5 — Android platform services (native superset)

- [x] **Audio:** Android fetches/caches `.opus` tracks; `AudioPlaybackService`
      (Media3/ExoPlayer foreground service, `mediaPlayback` type) plays them with
      `USAGE_ALARM`, audio focus request, looping, volume, local wake lock, and
      an ongoing notification (Stop for previews; Snooze/Stop for alarm
      playback). JNI maps egui play/stop/volume and reports playing state back;
      preview and PlayAlarm use the same service. Verified Ogg Opus decode
      (`c2.android.opus.decoder`), preview, looping, foreground notification,
      remote Snooze/Stop and cleanup. [ ] Optional: MediaSession controls.
- [x] **Notifications:** `untamo_alarms` high-importance alarm channel +
      full-screen-intent notification with remote Snooze/Stop actions,
      `untamo_playback` playback channel, runtime POST_NOTIFICATIONS request
      launched from `MainActivity`, notification/deep-link tap opening
      PlayAlarm, `untamo_notifications` high-importance generic alert channel
      (`AppNotifications`), and NotificationType System/Toast/Both/None
      mapping (with permission opt-in from Settings and toast fallback) are
      implemented/verified on API 35 x86_64. Remote Snooze/Stop works both with
      the egui UI attached (Rust updates state + server) and headlessly from a
      killed process (Rust snapshot update + PUT + AlarmManager reschedule),
      with a recent-dismissal guard against duplicate launch intents.
      Dedicated countdown-timer reminders use shared Rust validation
      (`next_timer_reminder_at`/`timer_reminder_due`) and headless completion
      (`complete_timer_reminder`), with Kotlin `ReminderScheduler`/
      `ReminderReceiver` scheduling a separate exact AlarmManager intent,
      validating stale broadcasts against persisted state, and posting a
      `CATEGORY_REMINDER` notification on `untamo_notifications` with a Timers
      deep link (rescheduled on state saves, boot/time/timezone/package events,
      baseline/push sync, and activity lifecycle).
- [x] **Exact alarm scheduling:** `AlarmScheduler` uses
      `AlarmManager.setExactAndAllowWhileIdle` (`USE_EXACT_ALARM` +
      `SCHEDULE_EXACT_ALARM` maxSdk 32 fallback), computes earliest active alarm
      for the current device via Rust `nativeComputeNextAlarm` sharing
      `time_to_next_alarm_at`, persists a snapshot, and reschedules on every
      Rust state save, `BOOT_COMPLETED`, `TIME_SET`, `TIMEZONE_CHANGED`, and
      `MY_PACKAGE_REPLACED`. Baseline WorkManager periodic refresh (15 min) and
      push-triggered resync are implemented; both reschedule after syncing.
- [x] **Alarm firing (core):** `AlarmReceiver` (verified firing from a killed
      process via exact AlarmManager) starts foreground alarm audio at saved
      volume/repeat, posts high-priority alarm notification with full-screen
      intent, and launches MainActivity with an alarm extra; Rust cold-start and
      `onNewIntent` deep links enter PlayAlarm (including session-restore
      ordering fix). Existing PlayAlarm snooze/turn-off/task flows write back
      and reschedule through state saves. Notification Snooze/Stop actions
      verified with the UI attached and headless from a killed process; the
      alarm activity requests show-when-locked/turn-screen-on only for alarm
      launches and clears them when the alarm ends. Full-screen-intent
      validation uses `NotificationManager.canUseFullScreenIntent()` with a
      high-priority notification + tap-to-open fallback when denied.
- [x] **Background sync/offline (baseline, always available):**
      `BaselineSyncWorker` runs a unique 15-minute periodic network-constrained
      WorkManager job (and one-time syncs after offline writes/retries) calling
      headless Rust `sync_baseline`, which refreshes `/api/update` + web colors,
      merges/flushes offline alarm edits/inserts, marks failures pending, and
      reschedules `AlarmManager`. The egui UI reloads the persisted snapshot on
      sync events; session end cancels the schedule and login/session-valid/boot
      reschedules it. Verified on API 35 x86_64 emulator including offline
      headless snooze -> queued flush to server and alarm reschedule. Without
      opt-in push this is the fallback path; edits from other devices may wait
      up to the periodic interval or next app foreground sync.
- [x] **Permissions onboarding:** runtime CAMERA on first QR use and
      POST_NOTIFICATIONS prompt implemented; Android Settings shows live
      Notification permission, Full-screen alarms (`canUseFullScreenIntent`),
      Exact alarms (`canScheduleExactAlarms`), Alarm channel high-importance
      validation, and Battery optimization (`isIgnoringBatteryOptimizations`)
      statuses with Allow/Open buttons opening the relevant system
      settings/dialog, plus denied-state guidance. Generic alert notifications
      validate the `untamo_notifications` channel importance and fall back to
      toast when blocked.
- [x] **WorkManager periodic refresh / offline queue:** periodic snapshot sync
      and queued offline alarm edit/insert flush are implemented via
      `BaselineSyncWorker` + Rust `sync_baseline`; notification Snooze/Stop
      actions queue offline writes when the server is unreachable and trigger a
      one-time sync retry.
- [ ] **Haptics/UX:** optional short vibration on snooze hold/solve; respect
      system settings; stop when alarm stops.
- [x] Android Back and notification/alarm deep links: Back closes top
      modal/popover/history then backgrounds; alarm deep link (cold start from
      notification/receiver and `onNewIntent`) restores state and enters
      PlayAlarm. Non-alarm reminder notification taps pass an allowlisted route
      (`timers`, `stopwatch`, `alarms`) through `nativeOnNotificationRoute` and
      navigate after session restore; timer reminders open the Timers route.
- [x] Release packaging: adaptive launcher icon, versioning
      (`version.properties` + env/Gradle overrides), R8 minify/resource
      shrinking with ProGuard keep rules for JNI/GameActivity/WorkManager/Room,
      per-ABI split APKs (`arm64-v8a` required, `armeabi-v7a` optional,
      `x86_64` for emulator), env-configured release signing, AAB output,
      reproducible `--locked` `android/build.sh`, and `android/README.md`
      instructions. Verified release x86_64 install/launch on API 35 emulator
      and arm64-v8a release APK contents/signature/ELF statically.

### M6 — Opt-in autopush-rs push sync (Android background freshness)

- [x] **Deployment (`deploy/autopush/`):** integrated backend FCM bridge is
      the supported single-service deployment; external pinned autopush-rs
      remains optional and its configuration/ops guidance lives in
      `deploy/autopush/README.md` (no unverified Compose stack bundled).
      (`autoendpoint`, `autoconnect`, Redis/Valkey, `--no-default-features
      --features redis`), env template with generated `AUTOCONNECT__CRYPTO_KEY`,
      `AUTOEND__CRYPTO_KEYS`, `AUTOEND__AUTH_KEYS`, public
      `AUTOEND__ENDPOINT_URL`, autoconnect endpoint settings, FCM service
      account mount and `AUTOEND__FCM__SERVER_CREDENTIALS`; reverse-proxy TLS
      example; health checks; README covering secrets, backups/persistence,
      upgrades, VAPID key rotation (existing subscriptions must re-register),
      and MPL-2.0 patch notes if the FCM priority patch is needed.
- [x] **Backend config + migration:** env settings and validation
      (`AUTOPUSH_ENABLED`, endpoint origin, app_id, VAPID keys/subject, TTL,
      integrated `AUTOPUSH_FCM_CREDENTIALS`/base URL/registration TTL); add
      `push_subscriptions` model + Laravel migration; cleanup on session
      logout/expiry; never log secrets.
- [x] **Backend endpoints:** `GET /api/push/config`,
      `POST /api/push/subscription`, `DELETE /api/push/subscription` (session
      auth); validate endpoint origin/path and UUIDs to prevent SSRF; upsert
      per current session; tests for auth, validation, logout cleanup.
- [x] **Backend sender:** integrated FCM HTTP v1 sender (service-account
      RS256 OAuth JWT, `{"chid":...}` data-only wake cue, 404/UNREGISTERED
      pruning, 401/403 config errors, 429/5xx retry) plus VAPID v2 ES256
      external autopush-rs bodyless POST fallback (`TTL` + `Topic:
      untamo-sync`); debounce/coalesce per user+subscription; exclude
      originating session; background retries/backoff; called from existing WS
      broadcast/mutation sites (alarms, devices, timers, user edit, web
      colors); structured logs included; owner-authenticated
      `GET /admin/push-status` exposes delivery/bridge counters and last
      error/success timestamps for health/alerting.
- [x] **Android opt-in UI:** Android-only "Background sync" section in
      Settings with Off/Enabling/On/Error/Unavailable states, explanation,
      enable/disable/retry, last synced timestamp; hidden on desktop; disabled
      when `/api/push/config` says off, FCM token unavailable, or no Play
      services. Verified on API 35 emulator (server disabled → Unavailable,
      placeholder Firebase → Error/Retry).
- [x] **Android registration client (in `untamo-core` + JNI):** fetch config,
      obtain FCM token, POST `/v1/fcm/{appId}/registration` (served by
      integrated `backend` when FCM credentials are configured, or external
      autopush-rs) with FCM token + VAPID public key, register
      endpoint/uaid/channelID with backend, store bridge secret securely
      (Keystore AES-GCM), rollback on partial failure;
      FCM `onNewToken` → autopush PUT token (re-register on 404/410); daily
      WorkManager check-in GET; disable/logout/clear-settings cleanup via
      backend DELETE + autopush DELETE (offline retry). Real Firebase
      credential smoke still pending.
- [x] **Android receive + headless sync:** `FirebaseMessagingService` with
      `google-services.json` placeholder/setup docs; validate `chid`; enqueue
      unique WorkManager `untamo-push-sync` (network constraint); JNI
      `nativeSyncFromPush()` runs `untamo-core::sync_engine` without eframe;
      pulls `/api/update` + alarms/devices/web colors, updates locked snapshot,
      reschedules Android AlarmManager, notifies running UI/reload on resume;
      handle 401 session-expired path; ignore stale/invalid messages safely.
- [ ] **FCM priority/latency:** measure real background/Doze delivery; if
      normal-priority data messages are too slow, integrate pinned minimal
      `priority:"high"` patch to upstream FCM client with tests/MPL notice, or
      upstream PR. Keep push classified as best-effort hint.
- [ ] **Push tests (partial):** backend tests with mock autoendpoint
      (headers/JWT/TTL/Topic/bodyless/retry/prune/SSRF/origin/session
      exclusion) pass; Rust `untamo-core` tests cover bridge client lifecycle
      requests, sync engine update/401 snapshot handling, and push config
      states. [ ] Local integration with pinned autopush-rs + Redis, Android
      instrumentation tests, and physical-device real Firebase/Play services
      smoke still pending.
- [x] **Fallback verification (partial):** verified opt-in off/server push
      disabled shows Unavailable with no Turn On action; placeholder Firebase
      shows Error/Retry without crashing; no registration/keepalive/sync jobs
      are scheduled while opt-in is off. Baseline WorkManager periodic snapshot
      refresh was verified earlier on API 35 x86_64; re-verification in the
      current environment is tracked in `docs/CROSS_PLATFORM_TODO.md`.

### M7 — Verification, polish, delivery

- [ ] Unit tests: domain parity fixtures, formatting, storage round-trip/lock,
      API error mapping, token refresh scheduling, push client state machine.
- [x] `egui_kittest` widget/snapshot harness with wgpu golden comparisons:
      27 light/dark and desktop/mobile goldens covering login, register,
      activate, reset password, alarms, settings, device options, alarm editor,
      welcome, play alarm, user menu, profile, alarm colors, about, QR
      login/pairing, add device, delete alarm, timers, and stopwatch, plus
      admin/owner narrow semantic tests (see progress snapshot). [ ] Complete
      the remaining manual/pixel comparison pass against the captured TS
      reference baseline (alarm-card width/centering and Log Out outline
      already aligned); document tolerance for font
      rasterisation/antialiasing; Android-only push rows tested separately.
- [ ] Integration tests against a temp `backend` instance covering all REST
      endpoints, auth/activation/reset/QR, offline alarms, two-session WS sync,
      audio downloads, admin/owner flows, and push config/subscription flows.
- [ ] Android instrumentation/manual matrix: emulator API 35/36 x86_64 + at
      least two physical arm64 devices (different OEMs); API 26/28/31/33/35/36
      coverage where available for permission differences; test cold start,
      login (password + QR), add/edit/delete device/alarm, WS sync, audio
      preview, alarm while screen off, reboot persistence, Doze, timezone
      change, rotation, IME, camera permission, notification permission,
      full-screen intent, snooze/turn-off/task, process kill, offline start,
      low battery/OEM background restrictions. Capture `adb logcat` proving
      wgpu/Vulkan is the active renderer.
- [ ] Push end-to-end matrix: two logged-in devices (web/desktop + Android or
      two Androids), remote add/edit/delete/snooze alarm and device changes
      with Android backgrounded/killed in Doze → push wake arrives → headless
      sync updates snapshot and reschedules local alarm; verify originating
      session is not woken; verify opt-in off, disabled server, revoked/expired
      subscription, FCM token rotation, logout cleanup, offline/session-expired
      handling, and autopush/full stack restart.
- [ ] Performance/battery pass: idle repaint low, memory stable across route/
      modal navigation, no leaked textures (QR/emoji/audio art), APK size and
      startup time recorded; wgpu surface recreated cleanly after resume;
      measure push/worker wake battery/network impact.
- [ ] Accessibility/polish: AccessKit labels on interactive widgets, focus
      order, Escape/Enter handling, screen reader labels on Android where
      supported, contrast check against tokens, test at font scale/large DPI.
      Native custom controls/text inputs now expose AccessKit names and roles,
      kittest harnesses enforce the unnamed-input check, and tests cover tab
      order/wrap, Escape modal close, checkbox/button activation, slider arrow
      keys, WCAG AA palette/input/form/disabled token contrast, and 2x DPI/1.5x
      zoom mobile layouts; remaining: Android screen-reader pass on device and
      manual large-font/DPI review.
- [ ] Update top-level `README.md` with egui desktop/Android build/run
      instructions and opt-in push setup (autopush-rs deploy + Firebase +
      backend env), keeping existing web/backend docs intact; add helper
      build scripts without breaking root `build.sh` web packaging.
- [ ] Run `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`,
      `cargo test`, release desktop build, Android debug + release builds,
      backend tests (including push), and compose smoke for autopush-rs;
      attach artifacts only when requested.

---

## 6. Android design details / pitfalls

### Rendering and lifecycle

- Use the official current path: `eframe` with `android-game-activity`, a
  Kotlin `MainActivity : com.google.androidgamesdk.GameActivity` loading the
  Rust `cdylib`, and `android_main(app: AndroidApp)` constructing
  `NativeOptions { android_app: Some(app), renderer: Renderer::Wgpu, .. }`.
  Set `WGPU_BACKEND=vulkan` before eframe starts and log the selected adapter
  and backend. Do not enable prefab for GameActivity.
- eframe may invoke `android_main` again after the Activity is destroyed and
  recreated; keep process-global initialization in `OnceLock` and per-activity
  UI state owned by the app instance. Do not block the Rust main thread with
  long JNI waits.
- System UI: decide visible bars + edge-to-edge insets vs the example's
  fullscreen/hideSystemUI. Untamo needs status/nav bar insets and keyboard
  resizing; pass inset values (top/right/bottom/left, IME height, cutout) from
  Kotlin to Rust and apply as outer margins so overlays (toasts, modals,
  navbar gradient) respect safe areas. Avoid the old `32 px` status-bar hack.
- Handle `MainEvent::Resumed/Paused/Destroy`, `WindowEvent::Resized`,
  `ScaleFactorChanged`, soft keyboard events; request redraw only when needed.
- Start with `minSdk` 24–26 and `targetSdk` 36 (finalize in M4 spike based on
  GameActivity/Media3/CameraX requirements and Play policy). Test on emulator
  with Vulkan enabled and on real devices; emulator GL/Vulkan availability
  varies.

### Permissions and manifest (expected)

`INTERNET`, `ACCESS_NETWORK_STATE`, `CAMERA`, `POST_NOTIFICATIONS`, `VIBRATE`,
`WAKE_LOCK`, `FOREGROUND_SERVICE`, `FOREGROUND_SERVICE_MEDIA_PLAYBACK`,
`RECEIVE_BOOT_COMPLETED`, `SCHEDULE_EXACT_ALARM` (or `USE_EXACT_ALARM` only if
policy-qualified), `USE_FULL_SCREEN_INTENT`; activity attributes for
`showWhenLocked`/`turnScreenOn` on alarm launch. Avoid
`REQUEST_IGNORE_BATTERY_OPTIMIZATIONS` unless clearly justified; deep-link to
battery settings instead. Declare camera hardware as optional so devices
without cameras can install and use password login; handle no-camera scanner
state. Configure `android:configChanges` appropriately for orientation/resize
or let eframe recreate and restore state. Push adds the Firebase Messaging
service/receiver entries and uses existing `INTERNET`/`ACCESS_NETWORK_STATE`;
FCM requires Google Play services on the device.

### Camera QR scanning

- Desktop implementation: shared `untamo-egui::qr_camera` worker using
  `camera-rs` (`native` + `runtime-tokio` features: V4L2/Linux,
  AVFoundation/macOS, Media Foundation/Windows) with a latest-frame
  subscription capped at 15 fps, native-format conversion to RGBA
  (RGB/BGR/RGBA/BGRA/ARGB, Gray8, YUYV/UYVY, NV12/NV21, YUV420p, MJPEG via
  `image`), `rqrr` pure-Rust QR detection on luminance, and an egui texture
  preview in the QR login modal. The scanner sends frames/results through the
  existing async app event loop; stop/cancel/close/logout cancels and closes
  the session so the camera device is released.
- Android implementation (mirrors Tauri's `barcode-scanner` plugin): a native
  CameraX `PreviewView` (`COMPATIBLE`/TextureView mode so it composites above
  the GameActivity surface) is added to the GameActivity content view at the
  egui preview rect reported via JNI. CameraX binds `Preview` + `ImageAnalysis`
  (`STRATEGY_KEEP_ONLY_LATEST`, target 1280×720) to the Activity lifecycle;
  each `ImageProxy` Y-plane is forwarded over JNI to the shared Rust `qr_engine`
  (`rqrr` decode on luminance, crop + zoom applied in Rust) and closed after the
  synchronous decode completes. Pinch zoom uses a native `ScaleGestureDetector`
  on the preview view: `CameraControl.setZoomRatio` when
  the camera exposes a zoom range, otherwise a clipped `PreviewView` scale
  fallback so the preview still visibly zooms. Zoom/start/error/code events
  cross JNI into the shared Rust state/event loop.
- Result handling is shared with the manual fallback: validate JSON
  `{token, server}` (or raw token), set/apply server address, POST
  `/qr-login`, handle active=false as Activate and failure toast/NotValid.
- Errors are mapped from structured `camera-rs` kinds (permission denied,
  no camera, busy, timeout, unsupported format) into inline modal text plus
  error toast; no hanging scan state.
- Android: host requests runtime `CAMERA` permission and declares camera
  hardware optional; QR scanning uses the native CameraX + Rust `rqrr` overlay
  described above (no `camera-rs` capture on Android). Emulator testing uses a
  virtual-scene QR poster or the manual token/JSON fallback (plus unit-test
  fixtures for decode).

### Audio

- Alarm files are Ogg Opus. Android: Media3 ExoPlayer supports Ogg Opus and
  gives audio focus, looping, volume, notification/media session; run in a
  foreground service while alarm is playing/ringing. Use `AudioAttributes`
  with `USAGE_ALARM` so hardware alarm volume and Do Not Disturb behavior are
  respected; apply user volume setting as player volume.
- Keep ExoPlayer on the application main looper via the service; JNI commands
  should be asynchronous. Reflect actual `isPlaying`/ended state back to egui
  for `plays`. Stop service/notification when alarm ends or logs out.
- Preload/cache all tracks after login (TS `fetchAudioFiles`) so ringing does
  not depend on network; include bundled rooster fallback.

### Background alarms vs. browser behaviour

- The browser app only rings while a tab is alive. Android must be reliable:
  persisted snapshot → exact `AlarmManager` schedule → receiver →
  foreground service + full-screen PlayAlarm activity + ExoPlayer.
- Schedule the single next trigger for the current device (including snooze
  deadlines calculated with the same rules as `calcAlarmTime.ts`). After it
  fires or is snoozed/reset, schedule the next one. Recompute on every alarm/
  device/settings/snooze mutation, time/zone change, boot, and package
  replace. Also schedule a fallback WorkManager periodic sync (15 min minimum)
  to refresh from server and reschedule.
- Full-screen intent is restricted on newer Android versions. For alarm apps
  it is normally allowed; still check `NotificationManager.canUseFullScreenIntent()`
  and provide a high-priority notification + tap-to-open fallback. Explain
  exact-alarm and full-screen-intent permission prompts in-app.
- OEM battery managers may still delay/kill background work; test on physical
  devices, document limitations, and make alarm scheduling+notification as
  robust as OS policies allow.

### Push sync (autopush-rs via FCM)

- **FCM setup:** add Google Services Gradle plugin + `google-services.json`
  for the app's `applicationId` (non-secret config; template/doc for local
  builds/CI), `firebase-messaging` dependency, and
  `UntamoFirebaseMessagingService : FirebaseMessagingService` declared in the
  manifest for `com.google.firebase.MESSAGING_EVENT`. Obtain tokens with
  Firebase Messaging; never log them.
- **Data-only wake cues:** autopush's FCM bridge sends
  `message.android.data` (no notification block). `onMessageReceived` gets
  data keys; v1 autopush sends `chid` for a bodyless push (and optionally
  `body`/`con`/`enc`/`cryptokey`/`rid` if a payload is ever added — ignore
  those for now). Verify `chid` against stored channel, then enqueue sync; do
  not build a system notification for ordinary wake cues.
- **Headless worker:** use WorkManager unique work (`KEEP`/`REPLACE` policy,
  `NetworkType.CONNECTED`, backoff) so bursts coalesce and process death is
  safe. Worker loads the `.so` if needed and calls JNI
  `nativeSyncFromPush()`; it must not touch Activity/Window/wgpu/eframe.
  `untamo-core` sync must be idempotent, bounded-time, lock the state file,
  and catch/serialize failures into logs/state. Notify a live UI process via
  in-process callback/broadcast; otherwise UI picks up snapshot on next
  resume.
- **Play services gate:** check Google Play services availability before
  offering opt-in; if unavailable, show Unavailable + explanation and leave
  baseline fallback. Emulators must use a Google APIs/Play image with
  Google Play services for push tests.
- **Battery/latency:** FCM data delivery is best-effort and can be deferred in
  Doze depending on priority/OEM. Local exact alarms never depend on push
  timing. Measure real behavior; include optional notification warning and
  fallback periodic sync if pushes are delayed. The app should resync on every
  resume anyway.
- **Notification permission:** FCM data messages do not require
  POST_NOTIFICATIONS, but keep the existing runtime permission flow for alarm
  notifications and the session-expired alert.
- **Secrets:** the autopush bridge `secret` and session token live in
  Keystore-encrypted local storage; expose only connectivity/last-sync
  status, never the secret/FCM token, in UI/logs/bug reports.
- **No direct autoconnect client on Android in v1:** all Android push uses
  the FCM bridge. Direct WSS autoconnect support exists in autopush-rs
  (desktop-style clients) but is neither needed nor reliable for backgrounded
  Android and is deferred.

### Android networking/storage specifics

- `http://` LAN servers require cleartext allowance; use a network security
  config (or `usesCleartextTraffic`) since the address is user-configurable,
  and warn that HTTPS is recommended. Emulator reaches host at
  `http://10.0.2.2:3001`; physical devices need the PC's LAN IP. QR pairing
  should carry the reachable server URL.
- Token refresh, WebSockets, and rustls must work with Android's network
  stack; handle connectivity loss gracefully (toasts, Unknown session state,
  reconnect loop). Keep all state writes inside app-private storage; never log
  tokens/passwords.
- On process death, restore persisted session/devices/alarms/settings; if
  serving an alarm launch intent, route directly to PlayAlarm and restore
  enough state before ringing.

---

## 7. Testing and acceptance criteria

### Commands (expected)

```sh
cd native-gui
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
cargo run --release                      # desktop, wgpu
./android/build.sh                # cargo-ndk + gradlew assembleDebug (debug)
PROFILE=release ./android/build.sh # signed release APK/AAB

# push server + backend (opt-in feature)
# Integrated mode: configure AUTOPUSH_* in backend/.env (see deploy/README.md).
# External autopush-rs (optional): provision per deploy/autopush/README.md.
cd ../backend && cargo test         # includes push unit/integration tests
```

### Test layers

1. **Domain fixtures:** run TS/Node or hand-recorded fixtures for
   `calcAlarmTime`, `dayContinuationDays`, snooze, alarm normalisation, 12/24h
   formatting, settings timing conversion; assert exact equality.
2. **State/store tests:** reducer-like actions, offline alarm sync, token
   refresh, WS message handling, persistence round-trip/versioning/locking,
   shared sync engine, push registration state machine/cleanup.
3. **API integration:** temporary `backend` server with temp DB; exercise
   every route, auth headers, error shapes, file downloads, and two-session
   WS broadcasts (remember origin session is excluded by backend). Add push
   tests with a mock autoendpoint: config gating, subscription validation/
   SSRF, session exclusion, VAPID JWT/TTL/Topic headers, bodyless request,
   debounce/retry, 404/410 pruning, logout/session cleanup.
4. **Push server integration:** backend tests use mock FCM/autopush HTTP
   endpoints; for optional external autopush-rs provision it per
   `deploy/autopush/README.md` and verify autoendpoint logs, or use the
   integrated backend FCM bridge with a real Firebase service account. On
   device test real FCM/Doze delivery separately.
5. **UI tests:** `egui_kittest` with `snapshot` + `wgpu`; accessibility-driven
   clicks/typing for flows; golden snapshots per screen/modal/theme/viewport.
   Compare with TS Puppeteer captures visually; store reference images and
   diff artifacts for review. `eframe/inspection` + `egui_mcp` may be enabled
   in debug builds to inspect live runs. Android opt-in push controls get
   dedicated state tests without altering desktop goldens.
6. **Android:** Gradle unit tests where useful, JNI/bridge tests, manual device
   matrix above, `adb logcat` renderer assertion, alarm reliability drills
   (screen off, Doze, reboot, force-stop + relaunch, timezone/time change,
   airplane mode/offline alarm). Run Android release smoke tests before
   calling the milestone done. Push drills: opt-in on/off, background/killed
   wake, FCM token rotation/check-in, logout cleanup, expired session, server
   disabled/unreachable.

### Acceptance gates

- **Visual:** all live TS screens/overlays captured in the parity matrix match
  reference tokens/copy/layout at desktop and mobile sizes; only documented
  platform-native deviations (insets/title bars, touch behaviour, native
  notifications) differ. No default unstyled egui widgets remain.
- **Functional:** every checkbox in §4 passes on desktop against `backend/`;
  existing web frontend and backend tests remain untouched and passing.
- **Android:** installable APK; login, device/alarm CRUD, settings and WS sync
  work; camera QR login works; audio plays/loops/stops; alarm fires reliably
  from background/killed/screen-off/reboot with task/snooze/turn-off; all
  required permissions handled; wgpu backend logs confirm Vulkan on capable
  devices and the documented GLES fallback where Vulkan adapter limits are
  unusable (desktop builds keep no `glow` dependency; Android's wgpu GLES
  backend transitively uses `glow` inside `wgpu-hal`).
- **Push (opt-in):** with self-hosted autopush-rs + Firebase configured, an
  Android device that explicitly opts in receives remote alarm/device changes
  while backgrounded/killed, runs headless sync, and reschedules local alarms;
  opt-in off / server disabled / no Play services behaves exactly like the
  baseline with no push calls; disable and logout clean up server + autopush
  registrations; no push payload contains alarm data; secrets never appear in
  logs or UI; autopush deploy is pinned, TLS-only, and documented.
- **Quality:** fmt, clippy `-D warnings`, unit/integration/UI tests green;
  no panics on malformed API data, offline start, rotation, or lifecycle
  events; storage writes atomic and cleanup on logout works.

---

## 8. Risks and mitigations

| Risk | Impact | Mitigation / decision trigger |
| --- | --- | --- |
| wgpu/Vulkan driver differences or surface loss on Android | Black screen/crash on resume/rotation | M0 spike on emulator + ≥2 physical devices; pin eframe/wgpu/winit/android-activity; log adapter/backend; handle resumed/destroyed surface; only wgpu GLES fallback if needed, never glow |
| eframe Android GameActivity API/toolchain churn | Build/IME/lifecycle breakage | Pin eframe 0.38.x and matching `winit`/`android-activity`; follow `agdk-eframe` pattern; isolate Kotlin host; lock Gradle/AGP/JDK |
| Native platform work balloons | Delays parity | M0 proves JNI, QR, audio service, exact alarm first; keep bridge narrow and data-driven; reuse Kotlin libraries (CameraX/Media3/WorkManager) instead of reimplementing in Rust |
| Exact alarms / full-screen intent restrictions and OEM battery killers | Alarm fails to ring on time | Use AlarmManager exact + fallback notification; in-app permission onboarding; test Doze/reboot/OEMs; document OS limits; keep offline snapshot in native scheduler |
| TS behaviour quirks/bugs vs backend drift | "1:1" ambiguity | Capture fixtures early; `PARITY.md` logs deliberate fixes (HTTP error handling, Owner SQLite fields, touch adaptations, dead components omitted); default to matching user-visible copy/outcomes |
| Audio codec/audio-focus edge cases | Silent alarm or bad UX | Verify Ogg Opus decoding on desktop and Media3 on Android in M0; foreground service + USAGE_ALARM; test screen-off/volume/DND/audio interruption |
| egui lacks HTML widgets (date picker, colour picker, emoji picker, circular sliders, modals) | Visual/functional drift | Build custom widgets in M1 with kittest snapshots; egui 0.38 supports coloured emoji/fonts (`egui_extras` image helpers); extract tokens from computed TS styles |
| Hover/wheel-only interactions don't translate to touch | Unusable phone UI | Explicit tap/press-hold alternatives; design touch targets; hide tooltip-only affordances; test all flows with touch mode only |
| Android background WS cannot stay connected | Stale alarms after edits elsewhere | Opt-in autopush-rs push wake cues + headless sync/reschedule; baseline remains periodic WorkManager sync + resync on resume/fire; document opt-in/fallback limits |
| Autopush/FCM push delayed in Doze or normal priority | Background sync arrives late; user expects instant sync | Treat push as best-effort hint, never alarm trigger; local exact alarm still rings; M0 measures latency; minimal pinned `priority:"high"` patch/upstream PR if needed; resync on resume |
| Self-hosted autopush-rs operations (VAPID/CRYPTO/AUTH/FCM secrets, Redis data, public TLS proxy, upstream churn) | Push stops working, subscriptions break, credential leak | `deploy/autopush/` pinned compose/env template + proxy/ops README; backup keys and Redis (or accept re-register after loss); health checks; secret env/files outside git; VAPID rotation documented (endpoints bound to key hash → re-register); MPL-2.0 notice for patches |
| Google Play services / Firebase dependency and opt-in privacy | De-Googled devices can't use push; users wary of third-party wake service | Default-off explicit opt-in with disclosure; disable/logout unregisters and wipes state; no push calls while off; bodyless cues only; Play-services unavailable state + baseline fallback; self-hosted autopush, not Mozilla public service |
| Push endpoint abuse / SSRF / secret exposure from client-supplied subscription | Backend tricked into POSTing to arbitrary URLs or leaking tokens | Restrict endpoint to configured autopush origin + `/wpush/v2/`, validate UUIDs, HTTPS only, no redirects; never store/log bridge secret in backend; Keystore-encrypted client storage; tests |
| Push wake storms / mutation path blocking | API latency or DoS on backend/autopush | Async coalesced queue, exclude originating session, short TTL with `Topic: untamo-sync`, bounded retry/backoff, prune 404/410, failures never fail user mutations |
| Headless worker races UI state file or initializes UI by accident | Corrupted state/data loss/crash in background | `untamo-core` has no egui/wgpu deps; JNI sync path only calls core; locked atomic snapshot writes; unique WorkManager work; idempotent sync tests; UI reloads snapshot |
| WorkManager/headless core race/Native lib crash | Background sync crashes app process | Keep sync path minimal, catch panics, write failure markers, tests for process-death/lock contention; WorkManager backoff |
| Build/repo footprint (Gradle, NDK, large lockfile/binaries) | Slower CI / big repo | Cache Gradle/cargo in CI; ignore `android/.gradle`, `build`, `local.properties`, jniLibs output; commit lockfiles for egui; no generated binaries in git |

---

## 9. Definition of done

- [ ] `native-gui/` builds as desktop binary and Android APK/AAB using wgpu only.
- [ ] Every §4 parity item is checked off or explicitly documented as a
      platform adaptation in `docs/PARITY.md`.
- [ ] Golden/reference screenshot review passed for desktop and mobile layouts
      in light and dark mode.
- [ ] Automated tests green (domain, API integration, WS, kittest/goldens,
      Android bridge tests) and CI/commands documented.
- [ ] Android background alarm drill passed on physical devices (screen off,
      reboot, Doze, timezone change, offline snapshot, snooze/turn-off/task).
- [ ] Opt-in autopush-rs push sync implemented end-to-end: `deploy/autopush/`
      stack documented/pinned, additive `backend` push endpoints/sender/tests
      passing, Android opt-in UI + FCM bridge registration + headless sync +
      cleanup verified, and opt-out/fallback verified unchanged.
- [ ] `README.md` updated with desktop/Android build/run plus opt-in push
      setup (autopush-rs deploy, Firebase project, backend env); existing web
      frontend/backend workflow unaffected when push is disabled.

---

## 10. CBOR native wire transport (implemented)

Detailed protocol, compatibility matrix, and per-file checklist:
`docs/CBOR_PLAN.md`. Summary (all complete):

- [x] Add `ciborium` to `backend` and `untamo-core`; add shared CBOR
      encode/decode helpers and round-trip model/config/envelope tests.
- [x] `backend` HTTP: `Accept`/`Content-Type` negotiation middleware on all
      REST routes (including `/v1/fcm/*`, error bodies, 404 fallback, and
      `Vary`), content-type-aware request decoding at all 26 `parse_json`
      call sites, CBOR byte-string representations for captcha/audio endpoints
      and CBOR `null` for `/ping`, JSON default preserved, HTML/static routes
      unchanged; CBOR + regression tests.
- [x] `backend` WebSocket: `untamo.cbor` subprotocol negotiation,
      per-connection format in `WsHub`, binary CBOR `/action/{token}`
      broadcasts with identical envelopes, CBOR `/register-check`; mixed
      JSON/CBOR unit tests.
- [x] `untamo-core` client: CBOR HTTP request/response encoding with
      response `Content-Type` decoding, CBOR byte-string binary responses, and
      legacy-server JSON retry fallback; preferred CBOR + JSON fallback in the
      autopush/FCM push bridge client (`push.rs`) for `backend` `/v1/fcm/*`
      (external upstream/Google FCM/OAuth stay JSON where required); CBOR WS
      handshake for `/action` and `/register-check` with JSON text fallback;
      mock-server tests and updated `sync_engine` mocks.
- [x] Desktop/Android verification: live `backend` smoke test (CBOR
      register/login/CRUD/audio/bytes, register-check WS, two-session action WS
      broadcast), Android emulator login/session/audio/WS live check, `/v1/fcm/*`
      JSON+CBOR + push bridge fallback tests, legacy compatibility both ways,
      `/api/update` payload measurement (563 JSON vs 439 CBOR bytes), desktop +
      Android builds, fmt/clippy/workspace tests. Known framework limitation:
      router-generated 405 HTML pages remain HTML despite `Accept: cbor`.
- [x] Docs: update `README.md`, `docs/PARITY.md`, and this TODO; `native-gui/Cargo.lock`
      updated (backend lockfile is gitignored).
