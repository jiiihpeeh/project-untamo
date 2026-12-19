# project-Untamo
This is an attempt to create a synchronized alarm clock.

Currently the web interface + desktop and the backend seems to work.

Mobile app is WIP and needs to converted from expo to React Native CLI in the end or Tauri  if it progresses enough.



### TODO
Mobile

### Project

Backend: Rust using [Laravel for Rust](https://laravel.com/rust/docs) (Axum) with SQLite and Argon2id password hashing, in `back_rust/`. Legacy Go backend (Gin) is kept in `back_go/` for reference.

Web: TypeScript + React

Mobile: TODO. Possibly Tauri. Not compatible with API anymore.  TypeScript + React Native (currently uses expo)

Desktop: Modified version of the Web frontend using Tauri. NOTE:  While it has a quite similar code base it has significant changes to support desktop and workarounds to plausible issues with desktop web engines (buggy audio etc).

### Running the backend

```sh
cd back_rust
cp .env.example .env   # fill APP_KEY and, optionally, Untamo/email settings
cargo run
```

The server listens on `SERVER_HOST:SERVER_PORT` (default `0.0.0.0:3001`), applies pending database migrations on startup, and serves the web frontend from `back_rust/public/`. Run `cargo test` from `back_rust/` for the backend test suite.

Existing SQLite databases from the Go backend can be reused by pointing `DATABASE_URL` in `back_rust/.env` at the file (for example `sqlite://../back_go/untamo.db?mode=rwc`). Existing Argon2id password hashes remain valid.

### EGUI native frontend (in progress)

An alternative native frontend lives in `egui/` as a Cargo workspace:

- `egui/crates/untamo-core` — headless API client, models, alarm-time/domain logic, persistence and WebSocket sync.
- `egui/crates/untamo-egui` — `eframe`/`egui` 0.38 app rendered with **wgpu**.

```sh
# start the Rust backend first (see above), then:
cd egui
cargo run --release
```

The app currently implements session restore/login, registration/password reset/activation flows, Welcome/device selection, device management, alarm list/add/edit/delete/toggle with AlarmPop, circular ClockWindow time picker and ISO date input, offline alarm queueing/resync, alarm watching/ringing/snooze/Turn Off/Close Task modal with audio playback, settings/theme/color schemes, desktop native notifications, desktop taskbar icon and system tray (Show/Hide, Quit, hide-to-tray removes the Wayland window from the taskbar and keeps the app alive until Show/alarm recreates it), user menu/profile, admin/owner screens, the React/Lucide SVG icon set, QR pairing generation, QR login with live camera preview and scanning (shared Rust `camera-rs` + `rqrr` scanner, plus manual payload fallback), and an emoji picker. State is stored in the platform data directory (`untamo-egui/state.json`); override with `UNTAMO_EGUI_STATE` for testing.

An internal **Android** build is also working via the Gradle/Kotlin GameActivity host in `egui/android/` (wgpu Vulkan, edge-to-edge insets, IME bridge, Back handling, runtime camera permission, Camera2 preview, Media3 ExoPlayer Opus audio with foreground playback notification, exact AlarmManager scheduling with background alarm firing/deep-link into PlayAlarm, and opt-in Background sync via FCM with WorkManager keepalive/headless snapshot sync). `back_rust` includes an integrated push bridge/FCM HTTP v1 server when `AUTOPUSH_FCM_CREDENTIALS` is configured (or can target an external autopush-rs server when left empty). Build with `./egui/scripts/build-android.sh x86_64` (see `egui/android/README.md`); real FCM needs a real `google-services.json` and Firebase/autopush credentials, and baseline WorkManager refresh, notification-type polish, release packaging, and device smoke tests are still planned in [EGUI_AND_ANDROID_TODO.md](EGUI_AND_ANDROID_TODO.md).
