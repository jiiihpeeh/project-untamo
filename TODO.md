# Security & correctness TODO

Prioritized follow-ups from the project review. All code fixes are implemented; see verification notes at the bottom.

## High priority

- [x] **Require `adminToken` for admin/owner routes** (`backend/src/http/middleware/mod.rs`)
  - Rejects missing, empty, or mismatched `adminToken` using constant-time comparison.
  - Covered by `admin_and_owner_routes_require_matching_admin_token`.

- [x] **Fix reflected HTML injection via `X-Forwarded-Uri`** (`backend/src/http/handlers/assets.rs`)
  - Validates/escapes the forwarded URI and host/proto before use.
  - Covered by `forwarded_uri_header_cannot_inject_markup`.

- [x] **Replace or fix the account activation CAPTCHA** (`backend/src/support/captcha.rs`, `backend/src/http/handlers/auth.rs`, web/native activate pages)
  - Server generates a random 5-digit answer and renders it into a PNG; clients no longer derive the answer from the image hash.
  - Missing/empty/wrong captcha is rejected; captcha can be refreshed after a failed attempt.
  - Web and native activation UIs now show the image and accept user input.

- [x] **Revoke sessions after password reset/change** (`backend/src/http/handlers/auth.rs`, `backend/src/http/handlers/users.rs`)
  - Password reset deletes all user sessions and disconnects WebSockets.
  - Profile email/password changes require the current password; email uniqueness is checked.
  - Password change revokes all other sessions and disconnects their WebSockets.

- [x] **Validate expiry and active status for WebSocket sessions** (`backend/src/http/auth.rs`)
  - `find_session_by_ws_token` now enforces session expiry and `user.active`.
  - Token refresh/rotation and logout disconnect old sockets.

- [x] **Fix weekly Sunday alarm scheduling** (`core/src/domain/alarm_time.rs`)
  - Sunday is normalized consistently to day number 7.
  - Covered by `weekly_sunday_alarm_today_before_and_after_time`.

## Medium priority

- [x] **Make QR login token consumption atomic** (`backend/src/http/handlers/auth.rs`)
  - Token is consumed with a single `DELETE ... RETURNING` before creating the session.
  - Covered by `password_reset_revokes_sessions_and_qr_token_is_single_use`.

- [x] **Harden WebSocket hub lifecycle** (`backend/src/services/ws_hub.rs`)
  - Connections have unique IDs so old cleanup cannot remove a reconnected session.
  - Bounded queues drop slow clients and signal connection closure.
  - Covered by hub unit tests for reconnect and slow clients.

- [x] **Standardize authentication errors and add rate limiting** (`backend/src/http/handlers/auth.rs`, `backend/src/routes/untamo.rs`, `backend/src/http/handlers/sockets.rs`)
  - Unknown/mistyped credentials and recovery lookups use uniform responses; unknown login attempts still perform Argon2 work.
  - Throttle middleware added to login, registration, activation, recovery, QR login and push routes; WebSocket endpoints have manual per-IP limits.
  - Covered by `login_and_recovery_do_not_enumerate` and `forgot_password_is_rate_limited`.

- [x] **Restrict CORS** (`backend/src/config/cors.rs`)
  - Explicit methods/headers, `credentials: false`, configured origins via `UNTAMO_CORS_ORIGINS`, and local development origins only.
  - Covered by `cors_only_echoes_allowed_origins`.

- [x] **Restrict Android cleartext traffic** (`android/app/src/main/AndroidManifest.xml`, `android/app/src/main/res/xml/network_security_config.xml`)
  - Cleartext is disabled by default and permitted only for localhost/127.0.0.1/10.0.2.2.

- [x] **Protect desktop `state.json` permissions** (`core/src/state/storage.rs`)
  - Unix writes use mode `0600` before atomic rename.
  - Covered by `state_file_is_private`.

## Low priority / hardening

- [x] **Use checked arithmetic for timer `ends_at`** (`backend/src/http/handlers/timers.rs`)
  - Durations are capped at 100 years, `ends_at` is clamped, and remaining time is recomputed with saturating arithmetic.
  - Covered by `countdown_timers_clamp_duration_and_ends_at`.

- [x] **Fail closed on SMTP TLS fallback** (`backend/src/services/emailer.rs`)
  - No plaintext `builder_dangerous` fallback when relay/STARTTLS setup fails.

- [x] **Remove the fixed sample `APP_KEY`** (`backend/.env.example`)
  - Replaced with a placeholder and generation guidance.

- [x] **Rate-limit / restrict push bridge registration** (`backend/src/http/handlers/push_server.rs`, `backend/src/routes/untamo.rs`)
  - Route throttles plus a per-app registration cap.

- [x] **Mask secrets in owner settings responses** (`backend/src/services/settings.rs`, `backend/src/http/handlers/admin.rs`)
  - GET/POST responses blank SMTP/database passwords; blank submitted fields preserve stored secrets.
  - Covered by `owner_settings_secrets_are_masked_and_preserved`.

- [x] **Return errors when device updates/deletes affect zero rows** (`backend/src/http/handlers/devices.rs`)
  - Returns 404 when no owned device row matched.
  - Covered by `device_update_and_delete_report_missing_devices`.

## Verification

- [x] Run `cargo test` in `backend/` (all tests passed)
- [x] Run `cargo test` in `core/` (all tests passed; live server test ignored as designed)
- [x] Build/check web (`PROFILE=release ./web/build.sh`, WASM checked and `backend/public` updated)
- [x] Run native-gui tests/snapshots (`cargo test` in `native-gui/`, 77 passed)
- [ ] Verify Android build and device smoke test — XML validated, but Android SDK/NDK was not available in this environment
