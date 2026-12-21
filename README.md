# project-Untamo
This is an attempt to create a synchronized alarm clock.

Currently the web interface + desktop and the backend seems to work.

Mobile app is WIP and needs to converted from expo to React Native CLI in the end or Tauri  if it progresses enough.



### TODO
Mobile

### Project

Backend: Rust using [Laravel for Rust](https://laravel.com/rust/docs) (Axum) with SQLite and Argon2id password hashing, in `back_rust/`. Legacy Go backend (Gin) is kept in `back_go/` for reference.

Web: Leptos 0.8 CSR (Rust/WASM) in `web/` with CBOR preferred and JSON fallback; legacy TypeScript/Preact reference frontend remains in `front/`

Mobile: TODO. Possibly Tauri. Not compatible with API anymore.  TypeScript + React Native (currently uses expo)

Desktop: Modified version of the Web frontend using Tauri. NOTE:  While it has a quite similar code base it has significant changes to support desktop and workarounds to plausible issues with desktop web engines (buggy audio etc).

### Running the backend

```sh
cd back_rust
cp .env.example .env   # fill APP_KEY and, optionally, Untamo/email settings
cargo run
```

The server listens on `SERVER_HOST:SERVER_PORT` (default `0.0.0.0:3001`), applies pending database migrations on startup, and serves the web frontend embedded into the binary (built from `back_rust/public/` at compile time, including precompressed Brotli/zstd sidecars; audio assets are embedded as well, so the release binary is self-contained like the Go backend). Dynamic REST responses (JSON/CBOR and generated HTML) are compressed on the fly with Brotli when the client sends `Accept-Encoding: br`; precompressed sidecars and already-compressed media (PNG, audio, fonts) are delivered as-is and never re-compressed. Both frontends also compress non-empty JSON/CBOR request bodies: the Leptos web client uses gzip through the browser's native `CompressionStream` (avoiding a WASM Brotli encoder), while the native egui client uses Brotli. The backend decompresses both `Content-Encoding: gzip` and `Content-Encoding: br` requests before parsing, and clients fall back to uncompressed requests when talking to older servers. Run `cargo test` from `back_rust/` for the backend test suite. Debug builds of `back_rust` and the native egui client emit `wire HTTP ...` / `wire WS ...` info logs (tracing target `untamo_wire`) with the route, selected encoding (`cbor` or `json`), status, response content type, and byte sizes; release builds omit them.

The web frontend is now a Leptos 0.8 CSR Rust/WASM SPA in `web/`. Build it directly with `cd web && ./build.sh` (or `PROFILE=release ./build.sh`), or run the root `./build.sh` to build both the release web bundle and the backend and copy `web/dist/` into `back_rust/public/`. Release builds optimize and strip the WASM with `opt-level = "z"`, LTO, and `wasm-opt -Oz` (~1.53 MB), minify the wasm-bindgen JS glue (`untamo_web.js`, ~25 KB) with esbuild (or terser/uglifyjs when available), and emit precompressed Brotli sidecars (`brotli -q 11 -w 24`) from the minified assets served with `Content-Encoding: br` (~420 KB WASM, ~6.4 KB JS). Emoji CBOR also gets an extreme zstd sidecar (`zstd --ultra -22 --no-check`, ~69 KB) negotiated via `Accept-Encoding` when Brotli is not preferred. The web client prefers CBOR (`application/cbor` / `untamo.cbor` WebSocket, plus `/assets/emoji-data.cbor` with JSON fallback) and logs `[wire] ...` details to the browser console in debug builds. The UI uses inline lucide SVG icons and keeps the existing Tailwind/DaisyUI styling with a dark-mode input palette. The legacy TypeScript/Preact frontend in `front/` remains for reference captures/comparison until the remaining parity items in `LEPTOS_FRONTEND_TODO.md` are finished.

Existing SQLite databases from the Go backend can be reused by pointing `DATABASE_URL` in `back_rust/.env` at the file (for example `sqlite://../back_go/untamo.db?mode=rwc`). Existing Argon2id password hashes remain valid.

### One-command logged-in test environment (back_rust + egui)

From the repository root:

```sh
cargo run            # debug backend + egui app
cargo run --release  # optimized backend + egui app
# aliases for the same launcher:
cargo demo
cargo demo-release
```

`tools/untamo-dev` builds both projects, starts `back_rust` on a free localhost port with an isolated SQLite database at `.untamo-dev/untamo.sqlite`, registers/logs in `demo@example.com` (password `Correct-Horse-Battery-Staple-77!`), seeds `Desktop`/`Phone` devices and `Morning alarm`/`Weekend alarm` if the database is empty, writes `.untamo-dev/state.json`, and launches the egui app with `UNTAMO_EGUI_STATE` set so it opens already logged in on Alarms. `back_rust` also negotiates CBOR (`application/cbor`) on all REST endpoints and WebSocket messaging (`untamo.cbor` subprotocol) while keeping JSON as the default for the web frontend and older clients; the native egui client prefers CBOR and automatically falls back to JSON when talking to older servers (including the autopush/FCM bridge when it only supports JSON). Closing the app stops the test backend; its request log is `.untamo-dev/backend.log`.

This environment does not touch `back_rust/.env`, the normal SQLite database, or another running server. Options after `--` (or after `cargo demo`): `--release`, `--debug`, `--reset` (recreate `.untamo-dev`), `--test-session` (print server/user/password/device/alarm info, then open the logged-in app and keep the backend alive until the app closes), and `--port PORT`. Running the egui binary itself with `--test-session` (for example `egui/target/debug/untamo --test-session`) delegates to the same root launcher, prints the server info, and opens the logged-in test-session app.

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

An **Android** build is also working via the Gradle/Kotlin GameActivity host in `egui/android/` (wgpu Vulkan, edge-to-edge insets, IME bridge, Back handling, runtime camera permission, Camera2 preview, Media3 ExoPlayer Opus audio with foreground playback notification, exact AlarmManager scheduling with background alarm firing/deep-link into PlayAlarm, remote alarm Snooze/Stop notification actions, permission onboarding, always-available baseline WorkManager sync/offline queue, and opt-in Background sync via FCM with WorkManager keepalive/headless snapshot sync). `back_rust` includes an integrated push bridge/FCM HTTP v1 server when `AUTOPUSH_FCM_CREDENTIALS` is configured (or can target an external autopush-rs server when left empty). Build split APKs for all supported ABIs (`arm64-v8a`, `armeabi-v7a`, `x86_64`) in one run with `./egui/scripts/build-android.sh` (debug) or `PROFILE=release ./egui/scripts/build-android.sh` (release), or pass specific ABIs such as `x86_64` (see `egui/android/README.md` for signing, versioning, ABI splits, and output paths); real FCM needs a real `google-services.json` and Firebase/autopush credentials, and device smoke tests plus remaining polish items are tracked in [EGUI_AND_ANDROID_TODO.md](EGUI_AND_ANDROID_TODO.md).
