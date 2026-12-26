# Untamo Leptos Web Frontend

Client-side rendered Leptos 0.8 SPA compiled to `wasm32-unknown-unknown` and
served as static assets from `backend/public/`.

## Build

```sh
cd web
./build.sh                            # debug WASM -> web/dist
PROFILE=release ./build.sh            # optimized WASM -> web/dist
UNTAMO_WEB_MODE=standard ./build.sh   # build without admin code
```

Browser tests (CBOR/content helpers, model/domain helpers, localStorage state,
and IndexedDB audio cache) run in headless Firefox via `wasm-bindgen-test`:

```sh
CARGO_TARGET_WASM32_UNKNOWN_UNKNOWN_RUNNER=wasm-bindgen-test-runner \
  cargo test --target wasm32-unknown-unknown
```

Dependency-free browser smoke E2E (requires a running seeded backend and
Chromium/Chrome):

```sh
UNTAMO_E2E_SERVER=http://127.0.0.1:3001 node web/e2e-smoke.mjs
```

Run the same smoke against forced JSON REST/WebSocket fallback:

```sh
UNTAMO_E2E_SERVER=http://127.0.0.1:3001 UNTAMO_E2E_FORCE_JSON=1 \
  node web/e2e-smoke.mjs
```

The forced-JSON diagnostic is enabled in the web client by setting
`localStorage["untamo-force-json"] = "1"` before the app boots; it makes REST
and `/action` WebSocket traffic use JSON even when the server supports CBOR.
The smoke checks the negotiated REST `Content-Type` and WebSocket subprotocol,
covers login/logout, alarm CRUD, remote alarm sync over the action WebSocket,
settings (theme/toolbar/time format/color schemes), profile/about/session
refresh, device QR pairing and add/edit/delete, stopwatch/timer interactions,
dialogs, and route navigation, and fails on uncaught page exceptions.

The build uses `wasm-bindgen` (matching the pinned `wasm-bindgen` crate
version) and copies `index.html`, `style.css`, `extra.css`, fonts, logo/favicon,
and `assets/emoji-data.cbor` into `web/dist/`. `build.sh` links the crate with
`-Clink-args=--emit-relocs`, runs `tools/wasm-splitter` (backed by
`wasm_split_cli_support`), and then runs `wasm-bindgen` with
`--keep-lld-exports` on the split main module. The resulting `dist/pkg/`
contains:

- `untamo_web.js` + `untamo_web_bg.wasm` — core app, shared state/engines,
  storage, transport, settings, and global modals.
- `__wasm_split.js` + `__wasm_split_manifest.json` — lazy-chunk loader.
- `split_auth_area.wasm` — login, register, activation, and password-reset
  pages.
- `split_alarms_area.wasm` — alarms, welcome, and play-alarm pages.
- `split_timers_area.wasm` — stopwatch and countdown-timer pages, including
  the timer picker.
- `split_admin_area.wasm` — admin/owner pages, modals, session actions, quotas,
  and admin/owner API calls (omitted in `standard` mode).
- `chunk_5.wasm` — small shared dependency chunk loaded only by the areas that
  need it (alarms, timers, admin).

Each route area is loaded through `LazyArea`, which uses Leptos's
`#[wasm_split]` fallible loader inside `Suspense` and shows loading, retryable
error, and loaded states. The returned view is wrapped in
`OwnedView::new_with_owner` so reactive context and cleanup remain attached to
the `LazyArea` component owner. Because chunks run in the same WASM
memory/table as the core module, reactive state, context, session data, API
client, and background alarm/timer engines are shared; navigating between
routes does not reload the page. Unvisited route chunks are never fetched.

Set `UNTAMO_WEB_MODE=standard` to build without the `admin` feature; no admin
chunk is emitted and `/admin`/`/owner` render the unavailable route. The other
route chunks are still split. The admin/owner API remains protected by the
backend's `require_admin`/`require_owner` checks regardless of which code a
client downloads.

The root `build.sh` builds this crate in release mode and copies
`web/dist/` into `backend/public/` while preserving
`backend/public/assets/emoji-data.json` for the egui build. `backend/build.rs`
then generates an embedded asset table, so the Rust server binary includes the
frontend and its `.br`/`.zst` sidecars at compile time and no longer needs a
`public/` directory next to the release executable.

Release builds use `opt-level = "z"`, fat LTO, `codegen-units = 1`, and
`panic = "abort"`; `wasm-bindgen` strips name/producer sections and
`wasm-opt -Oz` runs over the main and chunk WASM outputs when available (falling
back to `wasm-strip`). Current release sizes (raw / Brotli):

- core `untamo_web_bg.wasm`: ~1.55 MB / ~441 KB
- auth chunk: ~102 KB / ~31 KB
- alarms chunk: ~74 KB / ~29 KB
- timers chunk: ~141 KB / ~49 KB
- admin chunk: ~170 KB / ~53 KB
- shared `chunk_5.wasm`: ~3.7 KB / ~1.9 KB
- `untamo_web.js`: ~30 KB / ~7.5 KB; `__wasm_split.js`: ~1.5 KB / ~0.4 KB

`untamo_web.js` and `__wasm_split.js` are minified by the bundled Rust tool in
`tools/js-minifier` (`tola-minify`/Oxc, no Node dependency); `esbuild`,
`terser`, and `uglifyjs` remain fallbacks if the Rust tool is unavailable.

When `brotli` is installed, release builds also emit precompressed `.br`
sidecars (`brotli -q 11 -w 24`) for every WASM/JS chunk, CSS, CBOR/JSON emoji
asset, HTML, manifest, service worker, and SVG. When `zstd` is installed, the
emoji CBOR asset additionally gets an extreme `.zst` sidecar
(`zstd --ultra -22 --no-check`). The backend `Negotiate` middleware negotiates
`Content-Encoding: br` or `zstd` from `Accept-Encoding` (highest q-value wins,
ties prefer Brotli; raw fallback otherwise). The emoji CBOR sidecar is ~62.8 KB
with Brotli versus ~69.3 KB with extreme zstd, so Brotli remains preferred when
both are accepted while zstd-only clients get the `.zst` asset.

## Audio formats

Alarm tunes are stored on the server in Opus, FLAC, and WAV. The web client
feature-detects browser playback support and prefers **Opus, then FLAC, then
WAV**; desktop prefers **FLAC, then WAV** (rodio decodes FLAC); Android prefers
**Opus, then FLAC, then WAV**. Browser caches are keyed per tune and format
(`name.ext`) so switching to a preferred format does not reuse an older WAV
cache; legacy `name` WAV cache entries remain as a last-resort offline fallback.

## Transport


`web/src/api.rs` prefers CBOR (`application/cbor`, WebSocket subprotocol
`untamo.cbor`) for all REST and WebSocket traffic, decodes responses by
`Content-Type`, decodes CBOR byte strings for captcha/audio, fetches the CBOR
emoji dataset (`/assets/emoji-data.cbor`), and retries JSON for older servers
(including `/action` and `/register-check` WebSocket handshakes). Debug builds log `[wire] ...` details to the browser console;
release builds omit them. `web/src/state.rs` persists state under the same
`localStorage` `store`/`ui-theme` keys as the legacy frontend.

## Status

The Leptos SPA now includes CBOR-first emoji data (`/assets/emoji-data.cbor`
with JSON fallback), lucide SVG icons, QR pairing image generation with the app
logo embedded (error-correction level Q), camera QR
login scanning where `BarcodeDetector` is available (manual payload entry is
debug-only),
emoji picker, alarm editor time/tune pickers, browser notifications, task
modal, admin/owner settings, color scheme management, dark input contrast,
session refresh, a stopwatch with saved sessions plus frontend-generated CSV and
server-generated XLSX export through the File System Access save dialog (with
download fallback), and synced countdown timers with per-device selection and a
finished-timer popup. WebSocket transport also falls back to JSON when a legacy
server does not negotiate `untamo.cbor`.

When the backend has VAPID/autopush push configured, Settings → Background sync
enables standard browser Web Push (VAPID key from `/api/push/config`, endpoint
registered as `webpush`/`webpush`). The service worker handles bodyless wake-ups
by fetching `/api/update` with the stored session, caching it for the next
launch, notifying open clients to refresh, and showing a quiet notification when
no client is open. Alarms themselves still require an open tab or installed app;
push wake-ups only refresh/cache state.

Clock sliders and the infinite hour ruler support mouse drag, touch drag, and
wheel input; alarm cards toggle their action row on tap/click for touch devices
in addition to hover on desktop. Downloaded alarm tunes are cached in the
IndexedDB `untamo-audio` database (with legacy localStorage fallback) and
cleared on logout.

See `../docs/LEPTOS_FRONTEND_TODO.md` for remaining polish/verification items
(reference screenshots, mobile layout pass, retiring the legacy TypeScript
frontend archived in `../old_experiments/front/`).
