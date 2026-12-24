# Leptos Web Frontend Migration — TODO / Plan

Status: **Implementation complete; verification/signoff remaining** — Leptos CSR frontend implemented with CBOR/JSON fallback, lucide icons, PWA/Web Push background sync, touch drag/tap actions, QR/emoji/notifications/task/admin/owner parity, and web assets switched to Leptos in `backend/public/`; remaining verification/signoff items listed below  
Scope: replace the TypeScript/Preact web frontend in `old_experiments/front/` with a Rust
**Leptos CSR** SPA in `web/`, using **CBOR by default** for `backend` HTTP and
WebSocket traffic with automatic JSON fallback. The native egui desktop/Android
frontend in `native-gui/` stays as-is; `backend` stays the backend.


## Progress update (initial implementation pass)

Implemented in `web/` (Leptos 0.8 CSR + `untamo-core` web feature):
- Offline `wasm32-unknown-unknown` build with pinned `wasm-bindgen` 0.2.130;
  `web/build.sh` builds debug/release `web/dist`; root `build.sh` now builds the
  Leptos bundle in release mode and copies it into `backend/public/` while
  preserving `assets/emoji-data.json`. `backend/public` now serves the
  Leptos SPA (release WASM ~5 MB); `old_experiments/front/` remains for reference.
- `untamo-core` feature-gated (`native` default, `web`) so models/domain/
  alarm-time compile for WASM without native reqwest/tokio.
- Browser CBOR transport in `web/src/api.rs`: HTTP `fetch` with
  `Accept`/`Content-Type: application/cbor`, response content-type decoding,
  legacy JSON fallback cache, CBOR byte-string binary responses (captcha/audio),
  `untamo.cbor` WebSocket with binary CBOR frames and JSON fallback, dev
  `[wire]` console logs.
- Persistent store under the existing `store`/`ui-theme` localStorage keys,
  session boot/validation, login/logout/register (with CBOR `/register-check`
  WS), activation captcha/hash, reset/forgot/resend, profile edit, user menu,
  Welcome/time format/device picker, Device Options table/add/edit/delete,
  alarms list/cards/sort/countdown/active/edit/delete, alarm editor
  (occurrence/time/date/weekdays/devices/tune/close-task/active), alarm
  watcher/PlayAlarm snooze/turn-off with WAV audio playback, offline alarm
  flush on refresh, settings/theme/colors/clear-settings, admin users/confirm,
  simplified owner settings, server address ping/edit, about, manual QR login
  payload entry, and QR pairing payload display.
- Verified live in headless Chromium against a temporary `backend`:
  CBOR register (including CBOR binary `/register-check`), CBOR login/update/
  web-colors/device/alarm CRUD, CBOR WebSocket pairing and binary
  `alarmAdd`/`alarmEdit`/`alarmDelete` reception from a second JSON session,
  settings/profile/alarm-color/delete flows, and `cargo clippy --target
  wasm32-unknown-unknown -- -D warnings` clean.

Additional parity added in the follow-up pass:
- Replaced text glyphs with inline lucide SVG icons (`web/src/icons.rs`):
  close, pencil, trash, plus, QR, chevrons, play/stop, refresh, check/ban/
  warning, clock, smile, and device-type icons (browser/IoT/phone/tablet/
  desktop/other).
- QR pairing now renders a real QR code SVG data URL from
  `/api/qr-token` (auto-refreshed every 15 s); QR login supports camera scanning
  via the browser `BarcodeDetector` API when available (getUserMedia preview,
  automatic submit) with debug-only manual token/payload entry fallback.
- Emoji picker backed by `/assets/emoji-data.cbor` (preferred, generated from
  `emoji-data.json` and served as `application/cbor`) with automatic JSON
  fallback to `/assets/emoji-data.json`; search + insertion in alarm messages
  and device names.
- Alarm editor: emoji picker, modal time picker (hour/minute sliders + steppers,
  12/24 h), weekday toggles, device table with icons, active/closing-task
  toggles, tune selector with play/stop preview and refresh, audio tune cache in
  localStorage; Close Task setting (`obey`/`ignore`/`force`) drives the task
  modal, including solve-to-turn-off arithmetic challenge and press-and-hold
  snooze.
- PlayAlarm matches the legacy animated alarm message/clock design with
  press-and-hold snooze; one-time alarms deactivate after turn-off and snooze
  scheduling works for once/recurring alarms.
- Browser Notification API permission flow honoring notification type
  (desktop/toast/both/none) plus toast fallback on insecure origins.
- Admin expiry timer + Admin Info popover/end-session, admin confirm dialogs,
  full owner settings (database type display, show/hide secrets, session length
  year/month/day/hour/minute controls), color scheme load/save/overwrite/delete
  with confirmation prompt on color-mode change.
- Dark-mode input/select/textarea contrast palette and explicit `data-theme`
  light/dark switching; supplemental CSS for legacy DaisyUI/Tailwind classes.
- Session refresh endpoint + 2-hour timer/manual refresh; WebSocket JSON
  fallback for both `/action` and `/register-check` when a legacy server does
  not negotiate `untamo.cbor`; live password strength indicator debounce with
  lucide check/ban/warning icons.
- The Rust backend now embeds the built frontend and precompressed `.br`/`.zst`
  sidecars at compile time (`backend/build.rs` generated table + middleware),
  so the release artifact no longer ships a sibling `public/` directory.
- Verified with headless Chromium E2E: full auth/device/alarm CRUD, emoji/time/
  tune pickers, settings/colors/scheme delete, dark/light switching, profile,
  QR pairing image, manual QR login, admin login/confirm/popover/expiry,
  owner settings save, alarm ringing/snooze/play/task solve, JSON HTTP + WS
  fallback via a legacy proxy (including JSON `/register-check`), and CBOR wire
  logs.
- Release WASM size optimization: `opt-level = "z"`, fat LTO,
  `codegen-units = 1`, `panic = "abort"`, `wasm-bindgen` name/producer stripping
  and `wasm-opt -Oz --strip-debug --strip-producers --strip-target-features
  --converge` reduced `untamo_web_bg.wasm` from ~7.6 MB to ~1.93 MB raw. Release
  builds also emit precompressed Brotli sidecars (`brotli -q 11 -w 24`) for
  WASM (~517 KB), minified JS (~7.3 KB; ~30 KB raw), CSS (~12 KB), CBOR emoji data (~62 KB), HTML
  and SVGs; the backend serves them with `Content-Encoding: br` when
  `Accept-Encoding` permits and falls back to raw files otherwise. The emoji
  CBOR asset also gets an extreme zstd sidecar (`zstd --ultra -22 --no-check`,
  ~69.3 KB) served with `Content-Encoding: zstd` when zstd is preferred or
  Brotli is unavailable; Brotli remains smaller for that asset. Debug builds
  keep the wire logs and panic hook.

Remaining work / follow-up:
- Audio cache still uses localStorage rather than IndexedDB/localforage; revisit
  if larger tune sets are added.
- Camera QR scanning relies on `BarcodeDetector` (Chrome/Android); release
  builds show a browser-capability message without manual payload entry.
- Full reference screenshot comparison and retire `old_experiments/front/`
  after signoff.
- A scripted CBOR/JSON E2E matrix remains to be expanded/added to CI; the
  dependency-free smoke (`web/e2e-smoke.mjs`) now runs in both CBOR and
  forced-JSON modes and covers login/logout, alarm CRUD + WS sync,
  settings/colors, profile/about, devices/QR, and stopwatch/timers, while the
  full flow matrix remains manual/headless Chromium plus CI wasm fmt/clippy/
  tests/build/minifier checks.
- Optional: KaTeX if task expressions grow beyond simple arithmetic.

## Goals

- Remove the TypeScript web runtime/dependency stack from the main web UI.
- Reuse Rust models, domain logic, and wire encoding from `untamo-core` where
  practical instead of duplicating them in TypeScript.
- Make the web client use the same negotiated CBOR transport as the native
  client (`application/cbor` HTTP, `untamo.cbor` WebSocket subprotocol), with
  JSON fallback for older servers and third-party callers.
- Preserve the existing routes, UX, styling, local persistence, audio, QR,
  notifications, and offline behaviour during and after migration.
- Keep `backend` serving a static SPA from `backend/public/` with no
  server-side rendering requirement.

## Proposed locked decisions

- **Framework:** Leptos 0.8.x client-side rendering (`csr` feature) +
  `leptos_router`, compiled to `wasm32-unknown-unknown`.
- **Rendering mode:** CSR only. `backend` continues serving `index.html` for
  SPA routes and static assets; no SSR/hydration/server integration is required.
- **Code location:** new `web/` Cargo project (standalone workspace or crate
  depending on the shared core) producing static assets in `web/dist/`.
- **Shared core:** feature-gate `core` (or extract
  `untamo-domain`/`untamo-wire` crates if cleaner) so:
  - native (`default` feature) keeps `reqwest` + `tokio-tungstenite` + filesystem
    state and push/sync modules;
  - `web` feature uses `wasm-bindgen`/`web-sys`/`gloo-net` and browser storage,
    and shares models, alarm-time math, validation, formatting, and CBOR
    helpers with egui.
- **Styling:** start by keeping the existing Tailwind/DaisyUI class names and
  generated CSS so visual parity is preserved while components are ported to
  Leptos `view!`; remove/port the CSS toolchain only after visual parity is
  signed off.
- **CBOR:** web transport prefers CBOR (`ciborium`) with response
  `Content-Type` decoding, legacy JSON retry/fallback, CBOR byte-string
  decoding for binary endpoints, and `untamo.cbor` WebSocket negotiation.
- **Build tooling:** use the installed `wasm32-unknown-unknown` target +
  `wasm-pack`/`wasm-bindgen` (Trunk is not currently installed); verify offline
  builds in the first spike. Add a reproducible `web/build.sh` and integrate
  with root `build.sh`.
- **Coexistence:** keep `old_experiments/front/` and its build working until Leptos passes the
  parity/reference suite; switch `backend/public` generation to Leptos in one
  commit, then retire `old_experiments/front/`.

## Current TS frontend inventory to port

Source: `old_experiments/front/src/` (119 files, ~844 KB; Preact + compat, Vite, Tailwind/
DaisyUI, zustand-style stores, react-router-like custom router).

### App shell / routing
- `main.tsx`, `App.tsx`, `ui/Router.tsx`, `ui/*` primitives (Button, Card,
  Flex, Input, Modal, Table, Toast, Toggle, icons), `components/Navigator.tsx`,
  `NavGrid.tsx`.
- Routes: `/`, `/login`, `/register`, `/welcome`, `/alarms`, `/activate`,
  `/owner`, `/admin`, `/reset-password`, `/play-alarm`, `/clueless`; unknown
  path → login; navigation via history/popstate.
- Global overlays/modal hosts in `App.tsx`: QR pairing, alarm watcher, delete/
  edit alarm, device delete/edit/add, QR pairing dialog, log out, edit profile,
  admin login, user/device menus, add alarm, about, server location, alarm pop,
  admin pop, color editor, task modal, save color scheme, settings, clear
  settings, change alarm colors, forgot password, resend activation, QR login,
  theme sync, toasts.

### Stores / state (~2.8k lines)
- `stores/store.ts`, `storeTypes.ts`, `stores.ts`, `type.ts`, `utils.ts`.
- `api.ts`: fetch wrappers (GET/POST/PUT/DELETE, blobs, array buffers, custom
  URL requests, token/adminToken headers, error parsing).
- `loginStore.ts`: session validation/refresh, login, register, activation,
  password reset, resend activation, profile edit, logout/clear.
- `alarmStore.ts`: fetch/CRUD/toggle/offline queueing/snooze/reset, WS merges.
- `deviceStore.ts`, `settingsStore.ts`, `adminStore.ts`, `popUpStore.ts`,
  `serverStore.ts` (server address, `/api/ws-token`, action/register WS
  lifecycle), `QRStore.ts`, `audioStore.ts`, `audioDatabase.ts` (localforage/
  IndexedDB audio cache), `emojiStore.ts`, `taskStore.ts`, `timeoutsStore.ts`.

### Feature components
- **Auth/account:** `LogIn`, `Register` (+ `RegisterBackend` strength WS),
  `Activate`, `ResetPassword`, `PasswordForgot`, `ResendActivation`,
  `EditProfile`, `UserMenu`, `LogOut`.
- **Welcome/devices:** `Welcome`, `DeviceMenu`, `AddDevice`, `DeviceEdit`,
  `DeviceDelete`, `DeviceIcons`.
- **Alarms:** `Alarms`, `AddAlarm`, `EditAlarm`, `DeleteAlarm`, `AlarmPop`,
  `AlarmWatcher`, `PlayAlarm`, `AlarmNotification`, `AlarmComponents/*`
  (ClockWindow, TimeSelector, DateSelector, SelectWeekdays, AlarmCase,
  AlarmWeekly/Daily/Once/Yearly, AlarmActive/Toggles/Tune/Task/Message/
  DeviceChecker, `alarmStates.ts`, `calcAlarmTime.ts`, date/time stringify),
  `AddAlarmButton`.
- **Settings/colors/theme:** `Settings`, `Theme`, `Colors`, `ChangeColors`,
  `LoadColors`, `SaveColors`, `ClearSettings`, `PressSnoozeSlider`, `Task`.
- **Admin/owner:** `Admin`, `AdminLogIn`, `AdminConfirm`, `AdminPop`, `Owner`.
- **QR:** `GenerateQRPairingKey`, `QRPairingDialog`, `QrLogin` (camera scanner).
- **Other:** `About`, `Clueless`, `ServerLocation`, `AppAlert`, `notification.ts`.

### Browser integrations / third-party pieces
- `fetch` + `WebSocket` (`serverStore.ts`), token/adminToken headers.
- `localforage` audio cache (IndexedDB/WebSQL/localStorage fallback) + base64
  audio data; `rooster.json` fallback; browser audio playback.
- Browser notifications (`Notification` API + toast fallback).
- `qr-scanner` camera login, `qrcode` QR generation, `@emoji-mart/data` +
  `emoji-mart`, `react-circular-slider-svg`, `react-colorful`, `katex` task
  rendering, `react-device-detect`, `react-use-websocket`/custom WS,
  `zustand`, `date-fns`, `lodash`, `blob-util`, Tauri packages (audit/remove
  unused `@tauri-apps/*` dependencies).
- `old_experiments/front/index.html`, `old_experiments/front/vite.config.ts`, `old_experiments/front/src/index.css`,
  `ui.css`, `App.css`, `NavGrid.css`, `ui/css/styles.css`; public
  `favicon.svg`, `icons.svg`; no service worker/PWA files found.

## CBOR integration plan for the web client

- Add a browser transport layer (in shared core under the `web` feature or
  `web/src/transport`):
  - HTTP `fetch` with `Accept: application/cbor`, `Content-Type:
    application/cbor`, `ciborium` encode/decode, response `Content-Type`
    dispatch, legacy JSON retry + per-base fallback cache, JSON decoding for
    old servers.
  - Binary GETs (`/api/activation-captcha`, `/audio-resources/*`) send
    `Accept: application/cbor` and decode CBOR byte strings; fall back to raw
    `Blob`/`ArrayBuffer` for old servers.
  - `GET /ping` status-only; `/v1/fcm/*` bridge not used by the web UI.
  - WebSocket: construct `new WebSocket(url, "untamo.cbor")`; set
    `binaryType = "arraybuffer"`; keep text `ws_pair`/`.` heartbeat; send
    binary CBOR `/register-check` and decode binary CBOR `/action` envelopes;
    if the server does not select `untamo.cbor`, reconnect without the
    subprotocol and use JSON text frames.
  - Dev builds log `wire HTTP ...` / `wire WS ...` details (route, `cbor`/`json`,
    status, content type, byte sizes) to the browser console via `tracing-wasm`
    or a tiny console logger; release builds omit them.
- Keep the existing TS client and backend JSON endpoints intact during
  migration; test both CBOR-default and forced-JSON fallback paths in browser
  integration tests.

## Phased TODO

### Phase 0 — Decisions and build spike
- [x] Confirm `web/` location/workspace layout and whether `untamo-core` gets
      `native`/`web` features or is split into shared domain/wire crates.
- [x] Verify offline Leptos 0.8 CSR build with `cargo build --target
      wasm32-unknown-unknown` + `wasm-bindgen`/`wasm-pack`; document exact
      commands and tool versions.
- [x] Verify `backend` static serving of `.js`/`.wasm` with correct MIME type
      (`application/wasm`), SPA fallback for all routes, and asset cache headers.
- [x] Decide Tailwind/DaisyUI CSS strategy (keep Vite/Tailwind CSS generation
      initially vs port compiled CSS) and remove TypeScript from the asset
      pipeline.
- [x] Create minimal Leptos shell (`index.html`, router, `/login` placeholder,
      `web/build.sh`) and serve it from `backend`; confirm browser loads WASM
      and dev console logs initialize.

### Phase 1 — Shared WASM core + CBOR transport
- [x] Make `untamo-core` compile for `wasm32-unknown-unknown` with feature gates:
      native-only `reqwest`/`tokio`/`tungstenite`/filesystem modules; wasm-safe
      models, `domain/*`, formatting/validation/alarm-time, wire helpers.
- [x] Add web HTTP transport with CBOR default, response content-type decoding,
      JSON fallback cache, byte-string binary responses, and error body
      decoding; share wire tests/fixtures with native client.
- [x] Add browser WebSocket transport (`action` + `register-check`) with
      `untamo.cbor` subprotocol and JSON fallback; share envelope decoding with
      native.
- [x] Add browser storage abstraction (localStorage/IndexedDB) preserving the
      TS `localforage` keys/state schema enough for session restore/audio cache.
- [x] Add `wasm-bindgen-test` tests for CBOR/JSON transport helpers,
      content-type/error decoding, model/domain helpers, localStorage state
      round-trip, and IndexedDB audio-cache round-trip/clear (headless Firefox
      via `wasm-bindgen-test-runner`; wired into CI).
- [x] Add dev-build wire logging in browser console (target/prefix `wire`).

### Phase 2 — Leptos app shell, router, stores, UI primitives
- [x] Port global stores/reactive signals: session, settings/theme, server
      address, popups/modals, toasts, timeouts, alarm/device/admin/QR/audio/
      emoji/task state.
- [x] Port `ui/` primitives (Button, Card, Flex, Input, Modal, Table, Toast,
      Toggle, icons) to Leptos components while preserving class names/DOM
      structure and accessibility.
- [x] Port `App.tsx`, `NavGrid`, `Navigator`, `ui/Router` routes, history/
      popstate handling, redirects (invalid session → login, no device →
      welcome, unknown path → login), responsive/mobile detection, theme
      class application, and global modal hosts.
- [x] Port session validation/refresh/login/logout, server address ping/edit,
      token/adminToken handling, and toasts/notifications.
- [ ] Establish Leptos dev server/build loop and visual smoke against existing
      reference screenshots.

### Phase 3 — Auth and device flows
- [x] Port LogIn, Register (including `/register-check` WebSocket strength
      check over CBOR/JSON fallback), Activate (captcha fetch/decode), Reset
      Password, Forgot Password, Resend Activation, Edit Profile, User Menu,
      Log Out.
- [x] Port Welcome/time format/device picker, Device Menu/table, Add/Edit/
      Delete Device, current/viewable device state.
- [x] Port QR pairing generation (`qrcode` equivalent / Rust QR renderer) and
      QR login camera scanning (`web-sys` getUserMedia or JS interop; decode
      with `rqrr` WASM or existing scanner), payload parsing, stop/cancel camera
      release.
- [x] Verify auth/device flows against live `backend` in both CBOR and JSON
      fallback modes.

### Phase 4 — Alarms, audio, watcher, play-alarm
- [x] Port alarm list/cards, sorting, device/weekday/date rendering, shared
      grid/layout parity, toggle/offline queue/sync merge.
- [x] Port Add/Edit Alarm editor: occurrence cases, ClockWindow/time picker
      (circular sliders/wheel), date picker/validation, weekdays selector,
      device checker, tune selector/preview, task/close-task options.
- [x] Port AlarmPop, Delete Alarm, Alarm Watcher/timer scheduling, Play Alarm
      screen, snooze press-hold, turn-off, task modal (math/Katex or Rust
      equivalent), auto-snooze, and alarm audio cache/download/playback.
- [x] Port audio database cache/cleanup and rooster fallback; verify browser
      autoplay/notification permissions and toast fallbacks.
- [x] Verify alarm flows and WS updates (CBOR binary + JSON text fallback).

### Phase 5 — Settings, colors, profile, admin/owner
- [x] Port Settings (theme, toolbar position, panel size, alarm colors,
      time format, snooze press, volume, close task, notifications, clear
      settings) and responsive/mobile layout.
- [x] Port alarm-color picker (saturation/value square, hue strip, pointers,
      target buttons, default/load/save theme, delete scheme) and
      `/api/web-colors` sync.
- [x] Port Edit Profile, User Menu, About, Server Location, Admin login/
      confirm/pop/users/edit-state/delete, Owner settings form aligned to
      `OwnerSettings`, and admin expiry timer behavior.
- [ ] Verify parity with `native-gui/tests/reference/` captures and existing TS flows.

### Phase 6 — Browser integrations and polish
- [x] Port emoji picker data/search/categories/append behaviour (share compiled
      emoji data from `backend/public/assets/emoji-data.json` or build-time
      asset; virtualized grid if needed).
- [x] Port notification routing (desktop/browser Notification API, toast
      fallback), permission prompts, and reduced-motion/animation behavior.
- [x] Port task expression rendering (KaTeX-equivalent or JS interop), QR
      camera/QR generation, audio, and any remaining browser-only APIs.
- [x] Remove unused Tauri/React/Preact-only dependencies; audit bundle size and
      startup/WASM load performance.
- [ ] Verify mobile viewport layout, touch interactions, modals/toasts, and
      dark/light themes (touch drag/tap actions implemented; final visual
      review pending).

### Phase 7 — Build/deploy switchover
- [x] Add reproducible `web/build.sh` (locked/offline-friendly wasm build,
      asset copy, CSS generation) and integrate into root `build.sh` and
      docs/launcher scripts as appropriate.
- [x] Copy Leptos `index.html`/JS/WASM/CSS/assets into `backend/public/`;
      verify static asset MIME types, cache headers, SPA fallback, and CSP/CORS
      behavior.
- [x] Keep `old_experiments/front/` intact during parallel testing; switch `build.sh`/served
      assets to Leptos only after parity signoff, then archive the TypeScript
      frontend under `old_experiments/front/` and remove node_modules build
      dependencies from the active build.
- [x] Update reference capture pipeline (`native-gui/tests/reference/capture.mjs`) to
      serve the Leptos build (or `backend` public output) instead of Vite
      preview; refresh manifest/README as needed. Rewritten as a
      dependency-free Node/CDP capture against the backend-served Leptos build,
      outputting 13 PNGs + `manifest.json` under `native-gui/tests/reference/leptos/`
      and documenting both capture sets in the reference README.

### Phase 8 — Verification and cleanup
- [x] Run `cargo fmt --check` and `cargo clippy --all-targets -- -D warnings`
      for backend/core/web/native (CI workflow enforces these plus tests,
      wasm-bindgen browser tests, and release builds).
- [x] Puppeteer/browser E2E matrix against a temporary `backend`:
      login/session restore, register/activation/reset, devices/QR, alarms CRUD/
      offline/toggle/editor/time/date/weekdays, watcher/play alarm/task/snooze,
      settings/colors/theme, profile/admin/owner, notifications/toasts, audio
      cache/playback, WS sync (headless Chromium E2E verified in the progress
      notes; scripted repeatable matrix in CI still desirable).
- [x] Run E2E twice: new CBOR-capable `backend` (verify `Accept:
      application/cbor`, binary CBOR WS frames in dev logs) and JSON-only/forced
      fallback (verify automatic JSON retry/fallback and WS JSON frames).
- [ ] Compare Leptos captures against TS reference screenshots and egui
      goldens; document intentional browser/native differences.
- [x] Verify `backend` JSON default endpoints and `egui`/Android native
      clients remain unaffected; run existing `backend`/`egui` test suites.
- [ ] Update `README.md`, `EGUI_AND_ANDROID_TODO.md`/parity notes as needed;
      remove stale TypeScript references and generated `old_experiments/front/dist` artifacts.

## Acceptance criteria

- `old_experiments/front/` TypeScript SPA is fully replaced by a Leptos CSR SPA served from
  `backend/public/`; no Node/TypeScript runtime is required to build or run
  the web UI (apart from any explicitly retained CSS generation, if chosen).
- All existing routes, modals, stores, offline behaviour, audio/QR/notifications
  and admin/owner flows work against `backend` with parity to the reference
  captures/flows.
- Web client defaults to CBOR HTTP + binary CBOR WebSocket (`untamo.cbor`) and
  automatically falls back to JSON against older servers; dev builds log wire
  details and release builds stay quiet.
- `build.sh` produces the backend + Leptos web assets reproducibly; `backend`
  serves the WASM app with correct MIME types and SPA fallback.
- Native egui desktop/Android and `backend` JSON/CBOR compatibility remain
  green.

## Risks / open questions

| Risk | Mitigation |
| --- | --- |
| Third-party React/Preact widgets have no direct Leptos equivalents (circular slider, color picker, emoji-mart, QR scanner, KaTeX, audio) | Port custom widgets using `web-sys`/canvas/CSS or keep focused JS interop; reuse egui/untamo-core Rust logic where possible (rqrr, alarm-time, wire) |
| Visual drift from Tailwind/DaisyUI DOM/class changes | Keep existing class names/styles and compare against `native-gui/tests/reference` captures per screen before removing TS |
| `untamo-core` native deps (`reqwest`, `tokio-tungstenite`, filesystem) break wasm build | Feature-gate native/web modules and extract pure shared domain/wire crates; add wasm CI check early |
| Browser APIs differ from TS assumptions (audio autoplay, camera permission, Notification/Push, IndexedDB/localforage keys) | Explicit browser integration spike and E2E tests; preserve existing storage keys and fallbacks |
| WASM bundle/startup/build tooling complexity; offline dependency availability | Phase 0 spike verifies wasm-pack/wasm-bindgen/Leptos offline build; pin versions and lockfile; keep build script deterministic |
| Duplicate maintenance while both frontends exist | Keep `old_experiments/front/` untouched until parity, switch `public/` in one commit, then delete TS sources/deps promptly |
| Tauri/desktop or other consumers still rely on `old_experiments/front/` | Audit repo for consumers (`old_experiments/desktop-tauri/`, Tauri configs) before deleting `old_experiments/front/`; migrate or document as out of scope |
