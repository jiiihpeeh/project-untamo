# CBOR Native Wire Transport Plan (`back_rust` + egui desktop/Android)

Status: **Implemented** (desktop/Android client + back_rust HTTP/WebSocket, verified)  
Scope: Rust backend (`back_rust/`) and the native egui client shared by desktop
and Android (`egui/crates/untamo-core`, used by `untamo-egui`).

## Goal

Use CBOR (`application/cbor`) for native client ⇄ `back_rust` HTTP API traffic
and WebSocket messaging, while keeping every existing JSON endpoint and the
TypeScript web frontend working unchanged.

- Same paths, same serde schemas, same auth headers, same status codes.
- JSON stays the server default and the compatibility/fallback format.
- CBOR is negotiated per request/connection; the web frontend is untouched.

## Coverage and non-goals

CBOR is available on **every REST endpoint** in `back_rust/src/routes/untamo.rs`:
every JSON request/response (auth, session, devices, alarms, timers, web
colors, admin/owner, app push, the `/v1/fcm/*` push bridge, audio list, and
error/404/validation responses) negotiates CBOR, and binary REST endpoints
(captcha PNG, audio files) expose a CBOR byte-string representation in
addition to their default raw bytes. JSON remains the default everywhere.

### Endpoint representation coverage

| REST endpoints | Default (existing clients) | CBOR negotiated |
| --- | --- | --- |
| `POST /login`, `/logout`, `/register`, `/api/activate-account`, `PUT /resend-activation/{email}`, `PUT /forgot-password/{email}`, `POST /reset-password`, `/qr-login`, `POST /api/admin` | JSON | CBOR map / `message` |
| `GET /api/qr-token`, `/api/is-session-valid`, `/api/user`, `/api/update`, `/api/refresh-token`, `/api/ws-token`, `/api/web-colors`, `POST /api/web-colors`, `PUT /api/edit-user/{email}` | JSON | CBOR |
| `/api/devices`, `/api/device`, `/api/device/{id}`, `/api/alarms`, `/api/alarm`, `/api/alarm/{id}`, `/api/timers`, `/api/timer`, `/api/timer/{id}` (GET/POST/PUT/DELETE) | JSON | CBOR |
| `/api/push/config`, `/api/push/subscription` (GET/POST/DELETE), `/admin/users`, `/admin/user/{id}`, `/admin/owner-settings` (GET/POST) | JSON | CBOR |
| `/v1/fcm/{app_id}/registration`, `/v1/fcm/{app_id}/registration/{uaid}` (GET/PUT/DELETE) | JSON (autopush bridge protocol unchanged by default) | CBOR if client negotiates it |
| `GET /audio-resources/resource_list.json` | JSON array | CBOR array |
| `GET /api/activation-captcha` (PNG), `GET /audio-resources/{filename}` (Opus/FLAC/WAV) | raw `image/png` / `audio/*` | CBOR byte string (`application/cbor`) wrapping the exact same bytes |
| `GET /ping` | empty `200` | CBOR `null` (`200 application/cbor`) |
| `404` fallback and JSON error responses (400/401/404/422/500 from handlers or session/admin middleware) | JSON | CBOR if negotiated |
| `GET /action/{token}`, `GET /register-check` | WebSocket JSON | WebSocket CBOR (see below); HTTP upgrade rejections honor `Accept` too |
| HTML app-shell routes (`/`, `/login`, `/alarms`, `/admin`, `/owner`, `/reset-password`, `/activate`, `/register`, `/welcome`, `/clueless`, `/play-alarm`) and static `/assets/*` | HTML/assets | not REST representations; remain HTML/assets |

### Push / autopush / FCM coverage

| Hop | Controlled by | CBOR behavior |
| --- | --- | --- |
| Native push bridge client (`untamo-core/src/push.rs`, used by Android/desktop `push_bridge.rs`) → `back_rust` `/v1/fcm/*` (integrated/self-hosted bridge mode) | both ours | Prefer CBOR (`Accept`/`Content-Type: application/cbor`); decode CBOR or JSON by response content type; retry once as JSON on JSON `400`/`415`; cache fallback per base URL. |
| Native push bridge client → external autopush-rs `/v1/fcm/*` (when `endpoint_base` points at upstream autopush-rs) | upstream autopush-rs | Upstream bridge is JSON-only; client attempts CBOR where safe and automatically falls back to JSON (response content type / retry + cache). If a self-hosted autopush-rs fork supports CBOR negotiation, the same client uses it without changes. |
| `back_rust` `PushService` → external Web Push/autopush subscription endpoint (`POST {endpoint}`) | Web Push / autopush-rs | Request is a bodyless wake (`TTL`/`Topic`/`Authorization` headers); there is no JSON/CBOR payload representation to switch. Keep standard bodyless HTTP. |
| `back_rust` `FcmClient` → Google OAuth token endpoint and FCM HTTP v1 `messages:send` | Google APIs | Google OAuth/form and FCM HTTP v1 are JSON-only third-party protocols (`data.chid` must be a JSON string map); CBOR is not possible, so keep JSON. |
| Google Play services FCM delivery to Android | Google Play services | OS/vendor-managed transport; cannot be changed. |
| `back_rust` `/api/push/config` + `/api/push/subscription`, and headless sync (`/api/update`, web colors, alarm flush) | both ours | CBOR via `ApiClient` / middleware; JNI/WorkManager result strings remain JSON. |

Non-goals / intentionally unchanged:

- Local `state.json` persistence (`untamo-core/src/state/storage.rs`) stays JSON.
- JNI/platform bridge strings (`push_bridge.rs`, `sync_engine::*::to_json`,
  Android WorkManager result payloads) stay JSON — local platform plumbing,
  not `back_rust` wire traffic.
- Existing JSON callers keep working by default: web frontend, external
  autopush-rs FCM bridge (when used), and Google FCM/OAuth APIs. `back_rust`
  `/v1/fcm/*` endpoints accept/return CBOR when negotiated, and
  `untamo-core/src/push.rs` prefers CBOR with automatic JSON fallback.
- HTML app-shell routes and static assets are not REST endpoints and stay
  HTML/assets; `/assets/emoji-data.json` is a static JSON asset.
- No new UI, no new user-facing setting, no new server migrations.

## Wire protocol

### HTTP

Media type: `application/cbor` (parameters such as `; charset=...` ignored).

**Response negotiation (server):**
- Request `Accept` prefers `application/cbor` (respect q-values; CBOR wins ties)
  → encode JSON-shaped responses as CBOR with `Content-Type: application/cbor`.
- Otherwise, if `Accept` is absent/`*/*` and request `Content-Type` is
  `application/cbor` → respond CBOR.
- Otherwise default to `application/json` exactly as today.
- Add `Vary: Accept, Content-Type` to negotiated JSON/CBOR API responses.
- Transcode all JSON responses, including errors (`400`, `401`, `404`, `500`
  from handlers and session/admin middleware), so the client can decode error
  `message` bodies uniformly.

**Request decoding (server):**
- `Content-Type: application/cbor` → decode CBOR body.
- Otherwise decode JSON as today (preserves existing permissive JSON behavior
  and all existing tests/web requests).
- Malformed body → `400 Bad Request` in the negotiated response format.
- Scope application: **every REST handler** in
  `back_rust/src/routes/untamo.rs`. `back_rust/src/http/response.rs::parse_json`
  (all 26 handler call sites across auth/devices/alarms/timers/users/admin/
  push/push_server) becomes content-type-aware; no REST endpoint is excluded.
- Binary REST endpoints (`GET /api/activation-captcha`,
  `GET /audio-resources/{filename}`) return raw media by default; when CBOR is
  requested they return a CBOR byte string (`application/cbor`) containing the
  exact same bytes. `/ping` returns empty `200` by default and CBOR `null`
  when CBOR is requested. Handle these via explicit representation helpers in
  those handlers so HTML/static responses are never wrapped.
- JSON→CBOR response middleware applies to every REST route, including
  `/v1/fcm/*`, admin/owner, and the `404` fallback; only HTML/static routes are
  left untouched.

**Client behavior (`untamo-core`):**
- Prefer CBOR: send `Accept: application/cbor`, serialize request bodies with
  CBOR and `Content-Type: application/cbor`.
- Decode success and error responses by response `Content-Type` (CBOR or JSON),
  so an older/JSON-only server still works for GETs.
- Legacy-server fallback for body requests: if a CBOR request returns a JSON
  (not CBOR) `400`/`415` — old `back_rust` rejects unknown body encoding with
  JSON — retry once as JSON and remember JSON fallback for that base URL.
  Expose an explicit JSON/CBOR/auto mode for diagnostics and tests.
- Raw-byte requests (`request_bytes` for captcha/audio) send
  `Accept: application/cbor`; if the response is `application/cbor`, decode the
  CBOR byte string back to bytes, otherwise return raw bytes unchanged (legacy
  server / raw fallback). `ping` remains status-only.

### WebSocket

Use the standard WebSocket subprotocol `untamo.cbor`; absence means JSON.

- **`/action/{token}`** (`back_rust/src/services/ws_hub.rs`,
  `http/handlers/sockets.rs`, `untamo-core/src/api/ws.rs`):
  - Handshake offers `Sec-WebSocket-Protocol: untamo.cbor`; server selects/echoes
    it only if offered. Old clients/web send no subprotocol → JSON text frames.
  - Pairing (`ws_pair`) and `.` heartbeat remain text control messages in both
    modes (no protocol change for existing logic).
  - Broadcast envelopes (`{ "type": ..., "data": ... }`): JSON mode stays
    `Message::Text`; CBOR mode sends `Message::Binary` containing the CBOR
    encoding of the identical envelope struct. Encode once per broadcast per
    needed format in `WsHub`, and pick frame type per connection.
  - Client decodes both frame types: text → JSON, binary → CBOR. If an old
    server ignores the subprotocol it keeps sending JSON text and the client
    handles it transparently.
- **`/register-check`** (`sockets.rs`, `untamo-core/src/api/ws.rs`):
  - Same `untamo.cbor` subprotocol handshake. If selected, client sends a CBOR
    binary `RegisterRequest` and expects CBOR binary `RegisterCheckResponse`;
    otherwise JSON text. Server can also reply based on the incoming frame
    type (text → JSON, binary → CBOR) for robustness.
- Ping/Pong control frames and reconnect/backoff behavior are unchanged.
- Persisted `ws_action` / `ws_register` URLs stay unchanged; negotiation is in
  headers, not URLs.

## Compatibility matrix

| Client | Server | Result |
| --- | --- | --- |
| TS web (`front/`) | new `back_rust` | JSON (default, unchanged) |
| old native app | new `back_rust` | JSON (unchanged) |
| new native app | new `back_rust` | CBOR HTTP + CBOR WS binary frames |
| new native app | old `back_rust` | GETs decode JSON responses; body requests fall back to JSON; WS falls back to JSON text |

## Implementation plan / todo

### 1. Shared wire contract and dependencies

- [x] Add `ciborium = "0.2"` (0.2.2 is already in the offline registry cache)
      to `back_rust/Cargo.toml` and `egui/crates/untamo-core/Cargo.toml`;
      update both lockfiles.
- [x] Define media-type constants (`application/cbor`, `application/json`),
      `WireFormat`, and small `encode_cbor` / `decode_cbor` helpers.
- [x] Establish CBOR/JSON fixture parity tests (same serde types encode/decode
      identically) before wiring endpoints; verify maps with non-identifier
      keys (`wsToken`, `channelID`), enums, `[u8;2]`, `[u16;3]`, `i64`, `f64`,
      `Option`, `BTreeMap`/`HashMap`, `serde_json::Value` and `null`/empty body
      behavior.

### 2. `back_rust` HTTP negotiation

- [x] Add `http/wire.rs` (or `http/cbor.rs`): `Accept` q-value negotiation,
      request `Content-Type` detection, `parse_body<T>(&Request)` (CBOR when
      `Content-Type: application/cbor`, else JSON), explicit response helpers
      if needed, and bounded JSON→CBOR response conversion.
- [x] Add `negotiate` JSON/error response middleware around **all REST routes**
      (public/auth, session, admin/owner, `/v1/fcm/*`, and the 404 fallback),
      **outside** session/admin/owner middleware so `401` and validation errors
      are encoded too. Only HTML/static routes are left untouched. (Use Laravel
      global middleware with a path skip for HTML/static or outer route groups;
      keep `not_found` covered. Framework error responses and JSON error bodies
      on WebSocket upgrade rejections also honor `Accept`.)
- [x] Replace `parse_json` with the content-type-aware decoder (`parse_body<T>`)
      across all 26 handler call sites (auth/devices/alarms/timers/users/admin/
      push/push_server); no REST endpoint is excluded.
- [x] Add binary REST representation helpers used by
      `auth::activation_captcha`, `assets::audio_resource`, and `assets::ping`:
      default responses stay `image/png`, `audio/*`, and empty `200`; when CBOR
      is requested return `application/cbor` with a CBOR byte string of the
      exact bytes (or CBOR `null` for `/ping`). Never wrap HTML/static assets.
- [x] Response middleware: if CBOR requested and response is
      `application/json` with a non-empty body, collect bytes within a generous
      bound, decode JSON value, encode to CBOR with identical structure, set
      `Content-Type: application/cbor`, update/remove stale `Content-Length`,
      add `Vary: Accept, Content-Type`, and preserve status/other headers. On
      conversion failure or size overflow, fall back to the original JSON
      response and log a warning.
- [x] Ensure `Content-Length`, `204`/empty bodies, `HEAD`/static assets, and
      CORS preflight (`Allowed::Any` already permits headers) remain correct.
- [x] Add `back_rust` tests covering **every REST route group**: default/
      no-Accept JSON unchanged; CBOR auth/session/CRUD/admin/owner/push-app/
      `/v1/fcm/*` flows; JSON request + `Accept: application/cbor` returns CBOR;
      CBOR request + `Accept: application/json` returns JSON; CBOR error bodies
      (`400` malformed CBOR, `401` session/admin, `404` fallback); binary
      captcha/audio CBOR byte string decodes to identical bytes (`image/png`/
      `audio/*` default still works); `/ping` CBOR `null`; HTML app-shell routes
      remain HTML; `Vary`/`Content-Type` headers; existing JSON tests untouched.

### 3. `back_rust` WebSocket CBOR

- [x] Add `WireFormat` to `WsHub` connections; accept `untamo.cbor`
      subprotocol in `/action/{token}` (echo via `WebSocketUpgrade::protocols`)
      and pass format into `register`/`serve_action`. JSON when not offered.
- [x] Replace the pre-serialized JSON string broadcast payload with a typed
      envelope (`type`, `data`) encoded once as JSON text and once as CBOR
      bytes per broadcast; `send_to_user` picks `Message::Text` vs
      `Message::Binary` from each connection's format, preserving the existing
      origin-session exclusion and `ready` pairing guard.
- [x] `/register-check`: negotiate `untamo.cbor` subprotocol; select CBOR on
      binary input, JSON on text input; send `Message::Binary(cbor)` or
      `Message::Text(json)` matching the frame format (legacy clients still get
      JSON). Keep existing validation/default behavior.
- [x] Keep pairing/heartbeat text messages, Ping/Pong, connection replacement,
      and 10s server ping unchanged.
- [x] Add `WsHub` unit tests with mixed JSON and CBOR connections (text vs
      binary frames, identical decoded envelope, excluded session not
      delivered) and register-check framing tests for both formats plus
      malformed input resilience.

### 4. `untamo-core` HTTP and WebSocket client

- [x] Add `api/wire.rs` with `WireFormat`, encode/decode helpers, response
      `Content-Type` detection, and per-base legacy-server fallback cache
      (`auto` default; explicit JSON/CBOR override for tests/diagnostics).
- [x] `ApiClient::request` (all existing methods automatically covered):
      serialize body as CBOR; send `Accept: application/cbor` and
      `Content-Type: application/cbor`; decode success/error by response
      `Content-Type` (CBOR → ciborium, JSON/other → existing serde_json path);
      preserve empty-body, status canonical-reason, timeout, and auth-header
      behavior. On JSON `400`/`415` from a CBOR body request, retry once as JSON
      and cache JSON fallback for that base URL.
- [x] `ApiClient::request_bytes` sends `Accept: application/cbor`; if the
      response is `application/cbor`, decode the CBOR byte string for
      captcha/audio bytes, otherwise return raw bytes unchanged (raw/legacy
      fallback). `ping` stays status-only. `emoji_data()` continues to fetch the
      JSON static asset (`Accept: application/json` or content-type decode).
- [x] `api/ws.rs::check_password_strength`: connect offering `untamo.cbor`;
      use CBOR binary request/response only when the server echoes the
      subprotocol, otherwise JSON text; decode both frame types defensively.
- [x] `api/ws.rs::action_socket_loop`: connect offering `untamo.cbor`; keep
      pairing/heartbeat text frames; decode received text as JSON and binary as
      CBOR `ActionEnvelope`; keep reconnect/stop/heartbeat logic and accept
      JSON-text fallback from servers that did not negotiate CBOR.
- [x] `push.rs` native bridge client (`bridge_register`, `bridge_update_token`,
      `bridge_keepalive`, `bridge_unregister`): reuse the same wire helper to
      prefer CBOR for `back_rust` integrated `/v1/fcm/*` (CBOR request bodies
      plus `Accept: application/cbor`, decode by response content type), retry
      once as JSON on JSON `400`/`415` and cache JSON fallback per
      `endpoint_base`; keep JSON behavior for external upstream autopush-rs
      bridge and preserve auth headers/status/error semantics.
- [x] Add client tests using local mock TCP/WS servers: CBOR HTTP round-trip
      and error body, CBOR+JSON content-type decoding, legacy JSON fallback
      retry, CBOR byte-string binary responses + raw fallback for
      captcha/audio, `/register-check` CBOR and JSON fallback, `/action` CBOR
      binary and JSON text fallback, malformed payload ignored without panic.
      Update existing `sync_engine` mock servers to speak CBOR (and keep one
      legacy JSON-path test).
- [x] Add push bridge client tests: CBOR registration/update/keepalive/
      unregister against a mock integrated bridge, content-type JSON decode
      and legacy JSON retry fallback against a mock external autopush-rs
      bridge (no failed CBOR request repeated after fallback is cached), and
      existing JSON request assertions updated to cover both formats.
- [x] Add a typed round-trip test for every WS broadcast payload used by
      `/action` (`alarmAdd/Edit/Delete`, `deviceAdd/Edit/Delete`,
      `timerAdd/Delete`, `userEdit`, `webColors`) through CBOR into
      `ActionEnvelope` and the app's existing `serde_json::from_value` decode
      path (all payloads are string-keyed maps/primitives, no byte strings).

### 5. Desktop and Android integration

- [x] Verify every `back_rust` network call from `untamo-egui` goes through
      `untamo-core::ApiClient` / `api::ws` / `push.rs` bridge client
      (including `push_bridge.rs` and `sync_baseline`/`sync_from_push` headless
      sync; no direct reqwest calls in `untamo-egui`). CBOR then applies
      equally to desktop and Android with no UI/settings changes.
- [x] Reset/respect the per-base fallback cache when the server address
      changes; keep `ApiClient::new` call sites working with the CBOR default.
- [x] Confirm R8/ProGuard and Android native build need no new keep rules
      (pure-Rust ciborium); check APK size delta and startup time on emulator.
- [x] Verify desktop release and Android debug/release builds still succeed,
      and platform bridge JSON contracts (`push_bridge.rs`,
      `workmanager`/alarm bridge outputs, `state.json`) are unchanged.

### 6. End-to-end verification

- [x] Run `back_rust` tests, `untamo-core` tests, egui tests, `cargo fmt
      --check`, and `cargo clippy --workspace --all-targets -- -D warnings`.
- [x] Run desktop egui against a live test-env `back_rust`: login, session
      restore (`/api/update` + web colors), device/alarm CRUD, web-color save,
      profile/admin/owner reads, activation captcha and audio download (CBOR
      byte strings), and two-session live WS sync (JSON web client + CBOR
      native client see each other's changes). Verify logs show CBOR selected
      for native and JSON for web/fallback.
- [x] Run Android x86_64 debug APK on the emulator against a live CBOR
      backend (API 35): verified CBOR login, `/api/update`, web colors,
      audio-resource list + Opus audio downloads (CBOR byte strings), and
      `/action` WebSocket connection; menu/alarm editing and headless push sync
      flows are covered by the shared `untamo-core` tests and desktop live
      smoke test. Emulator logcat/server logs showed CBOR-backed requests.
- [x] Confirm TS reference frontend (`front/`) JSON compatibility: web files
      were untouched and existing `back_rust` JSON tests/`/ping` checks remain
      green; default requests without `Accept: application/cbor` still return
      `application/json`.
- [x] Exercise `/v1/fcm/*` push bridge with JSON (existing push tests) and a
      CBOR-negotiated check, plus `/ping` in both formats.
- [x] Exercise the native push bridge client against CBOR-capable
      `back_rust` `/v1/fcm/*` (register/token update/keepalive/unregister)
      and against a JSON-only external autopush-rs-style bridge (verify
      automatic fallback); confirm Google FCM HTTP v1/OAuth outbound calls
      remain unchanged JSON/form and existing push tests pass.
- [x] Measure representative payload sizes: `/api/update` (1 alarm + 1 device)
      was 563 bytes JSON vs 439 bytes CBOR (~22% smaller); live server logs
      showed 1–5ms API timings with no latency regression observed.
- [x] Test legacy compatibility both ways: new client against a JSON-only
      `back_rust` (or forced JSON mode) and old-style JSON client against new
      server.

### 7. Documentation and cleanup

- [x] Update `README.md`, `egui/PARITY.md`, and
      `EGUI_AND_ANDROID_TODO.md` with the negotiated CBOR transport notes,
      compatibility behavior, and test results; mark this todo complete.
- [x] Refresh lockfiles (`back_rust/Cargo.lock`, `egui/Cargo.lock`) and ensure
      no generated binaries/build artifacts are staged.

## Verification results

- `back_rust`: `cargo fmt --all -- --check`, `cargo clippy --offline --all-targets -- -D warnings`
  clean; all unit/integration tests pass (10 unit, 4 CBOR REST integration, 6 push, 5 existing untamo).
- `egui`: `cargo fmt --all -- --check`, `cargo clippy --offline --workspace --all-targets -- -D warnings`
  clean; `cargo test --offline --workspace` passes (30 `untamo-core` unit tests,
  8 `cbor_transport` integration tests, 62 `untamo-egui`/kittest tests, live
  backend smoke test ignored by default).
- Live `untamo-core` smoke against a real `back_rust` on a temporary DB passed:
  CBOR register/login/user/device/update/audio list/audio bytes,
  register-check WebSocket (CBOR binary) and two-session action WebSocket
  broadcast (CBOR binary envelope) — see
  `egui/crates/untamo-core/tests/live_backend.rs`.
- Android x86_64 debug all-ABI build succeeded; on API 35 emulator the new APK
  launched, logged in against a live `back_rust`, loaded session/audio/web
  colors, and opened `/action` WebSocket. Legacy JSON fallback and WebSocket
  JSON fallback are covered by `cbor_transport` and `sync_engine` tests.
- Desktop debug/release binaries and `back_rust` debug/release binaries built
  successfully.

## Known limitation

- Laravel's method router generates `405 Method Not Allowed` HTML responses
  before route middleware runs; a client sending `Accept: application/cbor` for
  a wrong method still receives that framework HTML page. All REST handlers,
  404 fallback, and JSON error responses honor CBOR negotiation.
