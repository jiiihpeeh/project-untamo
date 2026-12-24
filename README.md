# project-Untamo

Untamo is a synchronized alarm clock with a Rust backend, a Leptos web frontend,
a native egui desktop app, and an Android app built on the same egui + `untamo-core`
stack.

## Repository layout

| Path | Purpose |
| --- | --- |
| `backend/` | Rust backend (Axum via Laravel for Rust, Turso/libSQL local or networked, Argon2id, REST + WebSocket, CBOR/JSON negotiation, embedded web assets, push/FCM bridge, synced alarms/devices/timers). |
| `core/` | Shared `untamo-core` crate: headless API client, models, alarm-time/domain logic, persistence and WebSocket sync, used by both native and web clients. |
| `native-gui/` | Native desktop crate `untamo-egui` (eframe/egui 0.38 + wgpu app), built on `core/`. |
| `android/` | Gradle/Kotlin GameActivity host for the shared `untamo-egui`/`untamo-core` crates (wgpu Vulkan, IME/insets/Back bridges, notifications, FCM/WorkManager). |
| `web/` | Leptos 0.8 CSR web frontend compiled to Rust/WASM with CBOR-first transport and JSON fallback. |
| `tools/untamo-dev/` | Root `cargo run` launcher that builds/starts an isolated backend + egui session. |
| `docs/` | Parity ledger, CBOR transport plan, and remaining work checklists. |
| `old_experiments/` | Archived prototypes and reference implementations kept for history/reference only. |

## Unsafe code policy

- The root launcher, `core`, `backend`, `web`, and `tools/js-minifier` forbid
  `unsafe_code` through Cargo lints; adding any `unsafe` to those crates fails
  compilation.
- `native-gui` denies `unsafe_code` by default. Explicit, narrow
  `#[allow(unsafe_code)]` exceptions exist only for the existing JNI and
  Wayland FFI boundaries (`src/platform.rs`, `src/platform/desktop.rs`, the
  Android JNI modules, and a few isolated OS-interop helpers).
- New unsafe code anywhere else fails compilation. Removing or narrowing the
  existing FFI exceptions is welcome, but adding new ones requires an explicit
  code-review decision.

See [`old_experiments/README.md`](old_experiments/README.md) for the archive
contents and [`docs/README.md`](docs/README.md) for documentation links.

## Backend

```sh
cd backend
cp .env.example .env   # fill APP_KEY and, optionally, Untamo/email settings
cargo run
```

The server listens on `SERVER_HOST:SERVER_PORT` (default `0.0.0.0:3001`), applies
pending database migrations on startup, and serves the web frontend embedded into
the binary (built from `backend/public/` at compile time, including precompressed
Brotli/zstd sidecars; audio assets are embedded as well, so the release binary is
self-contained). Dynamic REST responses (JSON/CBOR and generated HTML) are
compressed on the fly with Brotli when the client sends `Accept-Encoding: br`;
precompressed sidecars and already-compressed media (PNG, audio, fonts) are
delivered as-is and never re-compressed.

### Database (Turso)

The backend uses Turso/libSQL for both embedded local and networked databases
(through the patched `backend/vendor/laravel-rust-database` driver):

- **Local (default):** `DATABASE_URL=sqlite://storage/app/untamo.db?mode=rwc`
  (or `file:storage/app/untamo.db`). No network or auth token is required.
- **Networked Turso:** set `TURSO_DATABASE_URL=libsql://your-db.turso.io` (or
  `DATABASE_URL=libsql://...`) and `TURSO_AUTH_TOKEN=...`. `TURSO_DATABASE_URL`
  overrides `DATABASE_URL`; the token is sent on each libSQL connection and is
  never exposed through the admin settings API.

Existing SQLite files from the old Go backend remain compatible with local
libSQL storage; point `DATABASE_URL` in `backend/.env` at the file.

Both frontends compress non-empty JSON/CBOR request bodies: the Leptos web client
uses gzip through the browser's native `CompressionStream` (avoiding a WASM
Brotli encoder), while the native egui client uses Brotli. The backend
decompresses both `Content-Encoding: gzip` and `Content-Encoding: br` requests
before parsing, and clients fall back to uncompressed requests when talking to
older servers. Run `cargo test` from `backend/` for the backend test suite.

Debug builds of `backend` and the native egui client emit `wire HTTP ...` /
`wire WS ...` info logs (tracing target `untamo_wire`) with the route, selected
encoding (`cbor` or `json`), status, response content type, and byte sizes;
release builds omit them.

## Web frontend

The web app is a Leptos 0.8 CSR Rust/WASM SPA in `web/`. Build it directly with
`cd web && ./build.sh` (or `PROFILE=release ./build.sh`), or run the root
`./build.sh` to build the release web bundle and backend, copy `web/dist/` into
`backend/public/`, and produce the release package under `build-project/`.

Release builds optimize and strip the WASM with `opt-level = "z"`, LTO, and
`wasm-opt -Oz` (~1.53 MB), minify the wasm-bindgen JS glue (`untamo_web.js`,
~25 KB) with esbuild (or terser/uglifyjs when available), and emit precompressed
Brotli sidecars (`brotli -q 11 -w 24`) from the minified assets served with
`Content-Encoding: br` (~420 KB WASM, ~6.4 KB JS). Emoji CBOR also gets an
extreme zstd sidecar (`zstd --ultra -22 --no-check`, ~69 KB) negotiated via
`Accept-Encoding` when Brotli is not preferred. The web client prefers CBOR
(`application/cbor` / `untamo.cbor` WebSocket, plus `/assets/emoji-data.cbor`
with JSON fallback) and logs `[wire] ...` details to the browser console in debug
builds. The UI uses inline lucide SVG icons and keeps the existing
Tailwind/DaisyUI styling with a dark-mode input palette. It also includes a
stopwatch with lap saving and CSV/XLSX export via a browser save dialog (with
download fallback), synced countdown timers with
per-device selection and a completion popup, and a server-generated XLSX export
endpoint (`/api/stopwatch/export.xlsx`). It is installable as a PWA with an
offline app-shell service worker; because browser timers require a live page,
alarms ring only while the tab/installed app is open (stated in Settings).
State refreshes on focus/visibility/online events and every five minutes while
open, with retry after transient startup failures. When the backend has
VAPID/autopush push configured, Settings also offers opt-in browser Background
sync: the service worker receives bodyless Web Push wake-ups, fetches and
caches `/api/update`, notifies open clients, and applies cached updates on the
next launch (local alarm firing still requires an open tab/app).

Existing SQLite databases from the old Go backend can be reused by pointing
`DATABASE_URL` in `backend/.env` at the file (for example
`sqlite://../old_experiments/back_go/untamo.db?mode=rwc`). Existing Argon2id
password hashes remain valid.

## Native desktop (egui)

The native desktop frontend is the `native-gui/` crate:

- `core/` — shared headless API client, models, alarm-time/domain logic,
  persistence and WebSocket sync.
- `native-gui/` — `untamo-egui` `eframe`/`egui` 0.38 app rendered with **wgpu**.

```sh
# start the Rust backend first (see above), then:
cd native-gui
cargo run --release

# package the Linux desktop client (bundle + install script)
./native-gui/package-linux.sh
# or run the full release script, which also packages the desktop client and
# writes build-project/SHA256SUMS (set UNTAMO_BUILD_ANDROID=1 to add APK/AAB):
./build.sh
```

The app implements session restore/login, registration/password reset/activation
flows, Welcome/device selection, device management, alarm list/add/edit/delete/
toggle with AlarmPop, circular ClockWindow time picker and ISO date input,
offline alarm queueing/resync, alarm watching/ringing/snooze/Turn Off/Close Task
modal with audio playback, settings/theme/color schemes, desktop native
notifications, desktop taskbar icon and system tray (Show/Hide, Quit,
hide-to-tray removes the Wayland window from the taskbar and keeps the app alive
until Show/alarm recreates it), user menu/profile, admin/owner screens, the
React/Lucide SVG icon set, QR pairing generation with the app logo embedded
(error-correction level Q), QR login with live camera
preview and scanning, an emoji picker, a stopwatch with lap saving and local
CSV/XLSX export via native save dialogs, and synced countdown timers with
per-device selection and a finished-timer popup. State is stored in the platform data
directory (`untamo-egui/state.json`); override with `UNTAMO_EGUI_STATE` for
testing. On Linux it installs an XDG autostart entry (`untamo --background`) so
the alarm watcher starts hidden in the tray at login; alarms ring from the
persisted snapshot even if the server is unreachable, survive suspend/resume
(ringing on wake if elapsed), and reschedule on timezone/DST changes. Use
`UNTAMO_DISABLE_AUTOSTART=1` to skip autostart installation. Choosing Quit
launches a detached `untamo --scheduler` process (when signed in) that keeps
watching the persisted snapshot, syncs periodically, and relaunches the app in
alarm-ring mode (`--ring <alarm-id>`) when an alarm is due or normally when a
countdown timer finishes; reopening the app stops the scheduler automatically.

## Android

The Android app uses the Gradle/Kotlin GameActivity host in `android/` around the
same `untamo-egui`/`untamo-core` crates (wgpu Vulkan, edge-to-edge insets, IME
bridge, Back handling, runtime camera permission, CameraX + ML Kit QR preview
and scanning, Media3
ExoPlayer Opus audio with foreground playback notification, exact AlarmManager
scheduling with background alarm firing/deep-link into PlayAlarm, remote alarm
Snooze/Stop notification actions, SAF save dialogs for stopwatch CSV/XLSX
exports, permission onboarding, always-available
baseline WorkManager sync/offline queue, and opt-in Background sync via FCM with
WorkManager keepalive/headless snapshot sync). `backend` includes an integrated
push bridge/FCM HTTP v1 server when `AUTOPUSH_FCM_CREDENTIALS` is configured (or
can target an external autopush-rs server when left empty).

Build split APKs for all supported ABIs (`arm64-v8a`, `armeabi-v7a`, `x86_64`)
in one run with `./android/build.sh` (debug) or `PROFILE=release ./android/build.sh`
(release), or pass specific ABIs such as `x86_64`. See
[`android/README.md`](android/README.md) for signing, versioning, ABI splits, and
output paths. Real FCM needs a real `google-services.json` and Firebase/autopush
credentials; see [`android/README.md#background-sync--fcm-setup`](android/README.md#background-sync--fcm-setup)
for the operational setup checklist. Device smoke tests plus remaining polish
items are tracked in
[`docs/EGUI_AND_ANDROID_TODO.md`](docs/EGUI_AND_ANDROID_TODO.md).

## One-command logged-in test environment

From the repository root:

```sh
cargo run            # debug backend + egui app
cargo run --release  # optimized backend + egui app
# aliases for the same launcher:
cargo demo
cargo demo-release
```

`tools/untamo-dev` builds both projects, starts `backend` on a free localhost
port with an isolated SQLite database at `.untamo-dev/untamo.sqlite`,
registers/logs in `demo@example.com` (password
`Correct-Horse-Battery-Staple-77!`), seeds `Desktop`/`Phone` devices and
`Morning alarm`/`Weekend alarm` if the database is empty, writes
`.untamo-dev/state.json`, and launches the egui app with `UNTAMO_EGUI_STATE` set
so it opens already logged in on Alarms. Closing the app stops the test backend;
its request log is `.untamo-dev/backend.log`.

This environment does not touch `backend/.env`, the normal SQLite database, or
another running server. Options after `--` (or after `cargo demo`): `--release`,
`--debug`, `--reset` (recreate `.untamo-dev`), `--test-session` (print
server/user/password/device/alarm info, then open the logged-in app and keep the
backend alive until the app closes), `--lan` (bind the test backend on `0.0.0.0`
so phone QR pairing on the local network works), and `--port PORT`. Running the
egui binary itself with `--test-session` (for example
`native-gui/target/debug/untamo --test-session`) delegates to the same root
launcher.

QR pairing payloads embed the app's server address, but when that address is a
loopback host (`localhost`, `127.0.0.1`, `[::1]`, or the Android emulator alias
`10.0.2.2`) the backend advertises the machine's LAN IPv4 address instead so a
phone on the same network can connect. The backend must be reachable on that
interface (`SERVER_HOST=0.0.0.0`, or `--lan` with the test session); set
`UNTAMO_SERVER_URL` to an explicit URL to override the advertised address
(for example behind a LAN reverse proxy or when published behind DNS).

## Documentation

The authoritative release-status checklist is
[`docs/RELEASE_READINESS.md`](docs/RELEASE_READINESS.md); other checklist
documents are implementation detail/history.

- [`docs/RELEASE_READINESS.md`](docs/RELEASE_READINESS.md) — release readiness: implemented vs automated-tested vs device-verified vs limitations.
- [`docs/PARITY.md`](docs/PARITY.md) — egui parity ledger and intentional differences.
- [`docs/CBOR_PLAN.md`](docs/CBOR_PLAN.md) — native CBOR wire transport plan/status.
- [`docs/EGUI_AND_ANDROID_TODO.md`](docs/EGUI_AND_ANDROID_TODO.md) — desktop/Android work checklist.
- [`docs/LEPTOS_FRONTEND_TODO.md`](docs/LEPTOS_FRONTEND_TODO.md) — Leptos web parity/status notes.
- [`docs/CROSS_PLATFORM_TODO.md`](docs/CROSS_PLATFORM_TODO.md) — remaining reliability, parity, push, release, and verification TODO (platform coverage expansion excluded).
- [`docs/ALARM_DELIVERY_TEST_PLAN.md`](docs/ALARM_DELIVERY_TEST_PLAN.md) — alarm delivery guarantees, scenario matrix, and release gate.
- [`docs/SYNC_CONTRACT.md`](docs/SYNC_CONTRACT.md) — synchronization contract: authority, conflicts, retries, and idempotency.
- [`docs/SECURITY_THREAT_MODEL.md`](docs/SECURITY_THREAT_MODEL.md) — security threat model and audit follow-ups.
- [`docs/ANDROID_DEVICE_TEST_MATRIX.md`](docs/ANDROID_DEVICE_TEST_MATRIX.md) — physical-device Android reliability test matrix.
- [`docs/OBSERVABILITY.md`](docs/OBSERVABILITY.md) — reliability signal inventory, metric schema, and alert runbook.
- [`docs/DISASTER_RECOVERY_DRILL.md`](docs/DISASTER_RECOVERY_DRILL.md) — recorded backup/restore drill results and limitations.
- [`REVIEW_TODO.md`](REVIEW_TODO.md) — follow-up checklist from the external code review.
- [`android/README.md`](android/README.md) — Android build, signing, push setup, and architecture notes.
- [`web/README.md`](web/README.md) — web build and transport details.
- [`deploy/README.md`](deploy/README.md) — production deployment (Docker Compose, systemd, TLS proxy, backups, push/VAPID rotation).
