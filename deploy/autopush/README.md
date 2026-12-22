# Optional external autopush-rs deployment

The supported single-service deployment is the backend's integrated FCM bridge
and push sender (`AUTOPUSH_FCM_CREDENTIALS` set); see
[`../README.md`](../README.md). In that mode the backend itself serves
`/v1/fcm/{app_id}/registration` and sends FCM HTTP v1 wake-ups, and browser Web
Push subscriptions are delivered directly to their push services with VAPID.

An external [mozilla-services/autopush-rs](https://github.com/mozilla-services/autopush-rs)
deployment is still supported when you leave `AUTOPUSH_FCM_CREDENTIALS` empty.
This directory intentionally does not ship an unverified Compose stack; pin a
tested upstream release/commit in your own deployment.

## Backend configuration for external autopush-rs

```sh
AUTOPUSH_ENABLED=true
AUTOPUSH_ENDPOINT_URL=https://push.example.com
AUTOPUSH_APP_ID=untamo
AUTOPUSH_VAPID_PUBLIC_KEY=...
AUTOPUSH_VAPID_PRIVATE_KEY=...
AUTOPUSH_VAPID_SUBJECT=mailto:admin@example.com
AUTOPUSH_PUSH_TTL_SECONDS=300
AUTOPUSH_FCM_CREDENTIALS=
```

`AUTOPUSH_ENDPOINT_URL` must be the public HTTPS origin that serves
`/wpush/v2/<token>` and the `/v1/fcm/<app_id>/registration` bridge endpoints.
The Android client obtains this config from `/api/push/config`; the backend
validates subscription endpoints against the configured origin.

## Operations checklist

- Pin `autoendpoint`, `autoconnect`, and Redis/Valkey versions; build
  `autopush-rs` with `--no-default-features --features redis` for small
  self-hosted deployments.
- Persist `AUTOCONNECT__CRYPTO_KEY`, `AUTOEND__CRYPTO_KEYS`, and
  `AUTOEND__AUTH_KEYS` outside git; keep them stable across restarts or all
  subscriptions break.
- Expose only `autoendpoint` through a TLS reverse proxy
  (`AUTOEND__ENDPOINT_URL=https://push.example.com`); keep router/admin ports
  private. Configure Firebase service-account credentials as
  `AUTOEND__FCM__SERVER_CREDENTIALS` for the chosen `app_id`.
- Monitor `/health` on autoendpoint/autoconnect and backend
  `GET /admin/push-status`; alert on delivery/config errors and stalled
  `lastSuccessAt`.
- Back up Redis/Valkey and crypto keys, or accept that clients must re-register
  after data loss. Rotating VAPID keys invalidates subscriptions; clients must
  disable/re-enable Background sync.
- If upstream FCM data-message priority is delayed in Doze, pin a minimal
  patch setting high priority and retain its MPL-2.0 notice.
- Push remains a best-effort sync hint; local Android `AlarmManager` and
  desktop/web local scheduling remain authoritative.
