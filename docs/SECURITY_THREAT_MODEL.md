# Security threat model

Status: initial review for `REVIEW_TODO.md` **P1.1**  
Last updated: 2026-12-24

This is a repository-level threat model and audit of the current codebase, not
an external penetration test or formal certification.

## Scope and trust boundaries

### Assets

- User account passwords and Argon2id hashes.
- Session bearer tokens, WebSocket tokens/pairing values, QR login tokens,
  activation and password-reset codes.
- Administrator/owner elevation tokens and owner settings (SMTP, Turso token,
  push/VAPID/FCM configuration).
- Alarm, device, timer, stopwatch, and profile data.
- Push bridge registration secrets, browser push subscriptions, and FCM tokens.
- Local client snapshots (`state.json`, web storage), audio cache, Android
  Keystore keys, and database/settings backups.

### Actors and boundaries

- **Anonymous internet client** → public auth, QR, push bridge, WebSocket, and
  static-asset routes.
- **Authenticated user** → per-user alarms, devices, timers, profile, colors,
  push subscriptions, and sync APIs.
- **Administrator / owner** → `/admin/*`, protected by both session auth and a
  short-lived `adminToken`; owner-only operations additionally require the
  `owner` flag.
- **Push bridge client (autopush/FCM)** → `/v1/fcm/*`, authenticated with a
  one-time bridge secret.
- **Other users** → must never read or mutate another user's resources.
- **Browser / desktop / Android process** → local state, tokens, and platform
  APIs. Desktop and browser storage are trusted only to the local OS/browser
  profile boundary; Android adds Keystore encryption for token fields.
- **Deployment infrastructure** → TLS termination, reverse proxy, database,
  backups, SMTP relay, and push credentials.

## Controls in place

### Authentication and sessions

- Passwords use Argon2id (`backend/src/support/password.rs`); unknown-account
  logins perform a dummy hash to reduce timing-based user enumeration.
- Login, registration, activation, recovery, QR login, admin login, and push
  routes have per-minute throttles in distinct per-route buckets; WebSocket
  handshakes have per-IP limits.
- Session validation requires an active user and an unexpired session.
- Password reset/change revokes sessions and disconnects WebSockets; logout
  deletes the current session and disconnects its sockets.
- Token refresh atomically rotates token, WebSocket token, and pairing value;
  the old token stops working.
- QR login tokens are single-use/consumed atomically, expire after 25 seconds,
  and the account activation flow uses a server-side captcha answer plus
  constant-time comparisons for activation/reset codes and admin tokens.
- Admin elevation tokens expire after 10 minutes and are compared using
  constant-time equality.

### Authorization

- Alarm, device, timer, web-color, and profile queries are scoped to the
  session user; update/delete operations include `AND User = ...` ownership
  predicates and return 404 when no owned row matched.
- `/admin/*` routes require an active administrator with a valid `adminToken`;
  user management and owner settings additionally require the `owner` flag.
- Owner and admin tokens/settings secrets are masked in API responses.
- Added negative tests for cross-user alarm/device modification and deletion,
  expired sessions, token rotation, and logout revocation.

### WebSocket

- `/action/{ws_token}` validates token length, rate limits handshakes, checks
  expiry and active status at connection time, and requires the per-session
  `ws_pair` handshake before broadcasts are delivered.
- Connections revalidate the session/WebSocket token every 60 seconds and close
  if the session expires, is revoked, becomes inactive, or fails validation.
- Broadcasts exclude the originating session and drop slow consumers instead of
  growing unbounded queues.
- WebSockets only deliver server events; state mutations go through
  authenticated HTTP endpoints with ownership checks.

### Browser-facing protections

- Browser clients send auth tokens in explicit headers, not cookies, so
  cookie-based CSRF does not apply to the API.
- CORS uses an explicit method/header allowlist, configured origins, localhost
  development origins only, and `credentials: false`.
- Forwarded URI HTML injection was previously fixed and covered by a regression
  test.

### Push and secrets

- Browser Web Push endpoints are allowlisted to HTTPS provider origins with
  path validation; autopush/FCM bridge IDs must be valid UUIDs and endpoints
  must match the configured push origin.
- Bridge registrations have rate limits and a per-app cap; bridge bearer
  secrets are compared in constant time and stored only as SHA-256 hashes.
- Push payloads are content-free wake-up hints; canonical state is fetched
  through authenticated APIs.
- Desktop `state.json` is written atomically with `0600` permissions; owner
  settings persistence also uses `0600`. Android token fields use AES-GCM via
  Android Keystore.
- QR debug logs no longer include token prefixes or account emails.

## Reviewed threats and resolutions

| Threat | Mitigation | Status |
| --- | --- | --- |
| Password guessing / credential stuffing | Argon2id + per-route throttles + uniform login errors | Mitigated; consider longer-term distributed rate limiting if scaled horizontally |
| Account enumeration | Uniform login/recovery responses and dummy hash cost | Mitigated |
| Session replay after expiry | Expiry check on every HTTP request and 60-second WS revalidation | Mitigated |
| Stolen/old token after rotation or logout | Atomic rotation, old-token invalidation, session deletion, WS disconnect | Mitigated and tested |
| Cross-user IDOR on alarms/devices/timers | Ownership predicates on reads/writes/deletes | Mitigated; cross-user alarm/device negative tests added |
| Unauthorized admin/owner operations | Active user + admin flag + valid `adminToken`; owner checks | Mitigated; existing admin/owner token tests |
| Brute force on admin elevation | Added per-minute throttle; 10-minute token; constant-time token compare | Mitigated |
| WebSocket token/session revocation delay | Immediate disconnect on logout/password change plus periodic revalidation on request-context-scoped socket tasks | Mitigated and tested (live rotation/logout expiry + periodic revalidation closure) |
| Push endpoint abuse / SSRF | HTTPS endpoint allowlist, origin/path validation, UUID checks, registration cap | Mitigated |
| Push bridge secret guessing | High-entropy secret, SHA-256 hash at rest, constant-time comparison, throttles | Mitigated |
| Secrets in application logs | Removed QR token previews and emails from debug logs; wire logs avoid auth headers; automated core/backend log-redaction tests and documented retention/rotation policy | Mitigated; verify production log retention/clipping settings |
| Malformed/forwarded HTML injection | Input validation/escaping + regression test | Fixed |
| Android token-at-rest exposure | Keystore AES-GCM for token, WS token, and pairing value | Partial; see below |
| Browser token exfiltration via XSS | Tokens are not persistently stored in cookies; no obvious injection found | Residual web-app risk; CSP/header hardening recommended |

## Residual risks and follow-ups

These are tracked risks, not known high-severity vulnerabilities:

1. **Android plaintext fallback:** if Android Keystore is unavailable or an
   encrypt/decrypt call fails, core storage falls back to plaintext JSON for
   compatibility. Verify this path on physical devices and consider failing
   closed for new writes or surfacing an explicit warning.
2. **Desktop/browser local storage:** desktop `state.json` relies on `0600`
   permissions, and web storage is readable by same-origin JavaScript. OS/keyring
   integration for desktop tokens and a stricter CSP/XSS review are future
   hardening.
3. **Long default session lifetime:** the default session length is configurable
   (365 days default in the sample config). Consider shorter defaults or idle
   expiry for internet-facing deployments.
4. **Admin elevation uses the account password:** compromise of a user password
   also permits admin elevation if the user is an administrator; MFA/webauthn is
   out of scope but recommended for production owner accounts.
5. **WebSocket token in URL path:** `/action/{ws_token}` follows the existing
   token-in-path protocol. Ensure reverse-proxy access logs are disabled or
   redact `/action/` paths.
6. **Recovery/activation codes stored in database:** reset/activation tokens are
   stored as plaintext values until use/expiry. Hash recovery tokens at rest in a
   future migration.
7. **Backups contain secrets:** database backups, settings storage, and push
   credentials must be encrypted and access-controlled; see deployment docs.
8. **Rate-limit storage is process-local by default:** the reference deployment
   is a single backend instance, so the default in-memory cache works for that
   topology. Before horizontally scaling, set `CACHE_STORE=database` (with the
   cache schema) or a shared cache/Redis backing store and verify limits across
   replicas.

## Verification

Security-relevant tests include:

- `protected_routes_require_a_valid_session`
- `sessions_rotate_expire_and_revoke_cleanly`
- `users_cannot_modify_or_delete_another_users_alarm_or_device`
- `admin_and_owner_routes_require_matching_admin_token`
- `password_reset_revokes_sessions_and_qr_token_is_single_use`
- `login_and_recovery_do_not_enumerate_accounts`
- `forgot_password_is_rate_limited`
- `forwarded_uri_header_cannot_inject_markup`
- push bridge secret/endpoint/rate/cap tests in `backend/tests/push.rs`
- Android stale alarm/action tests and state encryption compile checks

Before a production release, repeat the audit against the deployed TLS/proxy
configuration and physical Android device behavior, and verify that secrets are
excluded from production logs and backups.
