# Release readiness checklist

Status: **authoritative release-status entry point** for `REVIEW_TODO.md` P2.1  
Last updated: 2026-12-24

This document separates what is implemented, what is automated-tested, and what
still requires manual/device verification. Detailed implementation history and
working notes remain in the linked checklists; they are not release claims.

## Capability status

| Capability | Implemented | Automated evidence | Manual/device evidence | Known limitations |
| --- | --- | --- | --- | --- |
| Shared Rust core (`core/`) | Models, alarm/DST/snooze logic, persistence, CBOR/JSON, offline sync | Core 85 unit + 8 transport tests; clippy | n/a | See sync contract limitations |
| Backend API/REST/WebSocket (`backend/`) | Axum REST + WS hub, CBOR negotiation, auth/admin/owner, trusted proxy config, push bridge, migrations, distinct route throttle buckets | Backend 24 unit + 4 CBOR + 3 compression + 1 log-redaction + 9 push + 26 `untamo`/edit-user-rate-limit + 7 `ws_sync` integration tests; clippy | Deployment smoke pending | Multi-instance rate limits need shared store; admin token revocation and register-check limits covered |
| Web client (`web/`) | Leptos/WASM SPA, PWA, alarms, timers, stopwatch, settings, push sync | 6 wasm tests (headless Firefox), wasm clippy; release build; browser E2E (CBOR + forced JSON) covering offline alarm ring/turn-off/upload, admin/owner, profile, registration, service worker, and 390px layout checks | Headless browser checks passed; final real-browser/PWA/device review pending | Closed tab cannot ring locally; Web Push sync only |
| Desktop Linux (`native-gui/`) | egui app, tray/autostart, scheduler, suspend/resume, offline alarms, bounded log rotation, offline/401 refresh handling | 142 tests incl. snapshots; clippy | Desktop release matrix pending | Session process, not OS service; Linux only |
| Android host (`android/`) | JNI GameActivity, AlarmManager, WorkManager, FCM/push, audio/notifications | Rust Android check + Kotlin compile; API 29 `x86_64` AOSP emulator: login/device selection, Keystore-encrypted state, WorkManager backup/baseline sync, exact alarm firing in background (8-9 ms lateness), headless Snooze, headless timer completion/reminder/deep link, remote-edit reschedule; wgpu GLES fallback when Vulkan adapter limits are unusable | Physical device matrix pending; API 30+ AOSP/Play images hung during boot on this host | Doze/OEM and Keystore fallback require hardware validation; dedicated physical-device release sign-off pending |
| Alarm delivery | Shared due/catch-up/DST rules; Android stale-intent validation | `docs/ALARM_DELIVERY_TEST_PLAN.md` P0/C/D/A/W tests; headless browser offline ring; API 29 emulator background alarm fire + headless Snooze/timer reminder | Physical/browser matrix rows open | 60s catch-up; OS/browser constraints documented; push-disabled/network/server-unreachable cases need explicit evidence |
| Sync correctness | Contract, monotonic server timestamps, offline merge, removed-device pending-change reconciliation, idempotent creates, stale-response guards | Property tests in `core/src/domain/sync.rs`; lost-response, device-removal, expired-session, and long-offline tests; two-session + live WS `ws_sync.rs` tests incl. restart/reconnect/out-of-order/duplicate | Network-switch manual evidence pending with P1.4 | Whole-alarm LWW, no tombstones/offline delete, clock skew; 401 explicitly discards pending offline changes; server device delete does not rewrite existing alarm device lists |
| Security baseline | Auth/session rotation, ownership checks, distinct route throttle buckets, WS expiry revalidation, push validation, threat model | Security tests in `backend/tests/untamo.rs`/`push.rs` incl. rate-limit and live WS revalidation/rotation tests; clippy | Physical Android Keystore/TLS proxy audit pending | See `docs/SECURITY_THREAT_MODEL.md` residual risks |
| Android device verification | Matrix and scenario scripts defined | Build/install checks; API 29 AOSP emulator D4 smoke recorded | **Physical matrix not executed**; API 35 E1 boot blocked on this host | Blocks verified Android reliability claim until physical + API 35 E1 runs complete |
| Observability | Push status incl. delivery latency, logs, scheduler/device status, owner `/admin/reliability-status` counters incl. alarm failures and WS reconnect/closure reasons, structured client events incl. sync/pending age and WS/reconnect and alarm scheduling failures, health-check script, privacy-safe JSONL metrics collector, bounded client log rotation and retention policy | Backend log-redaction and counter tests; core tracing log-redaction tests; Python health-check and metrics-collector tests in CI; clippy | Alert check, collector schedule, and server log retention configuration not yet verified in production | Dashboard/metrics-pipeline configuration and aggregation of local client signals pending |
| UI, accessibility, performance | Cross-platform UI; automated accessibility/contrast and kittest groundwork | Core/native/web tests and clippy | Final visual review, real-device screen-reader, and battery/performance profiling pending | Tracked in historical `CROSS_PLATFORM_TODO.md` / `EGUI_AND_ANDROID_TODO.md` |
| Deployment & DR | Docker/systemd/Caddy/backup/restore/prune/scheduled backup scripts, migration recovery procedure, health-check script | Config/shell checks and Python backup/restore/migration/retention/hook tests in CI; local backup/restore drill recorded in `DISASTER_RECOVERY_DRILL.md` | Production deployment/Turso/live-push/offsite-hook restore drill pending | Automated local scripts verified; actual production offsite/encryption transport, remote Turso PITR, and live push recovery pending |
| Build/release automation | CI for backend/core/web/native/Android; release packaging | `.github/workflows/ci.yml`; local verification runs | Signed release/Play pipeline pending | Release signing requires external keys |

## Authoritative supporting documents

- [`ALARM_DELIVERY_TEST_PLAN.md`](ALARM_DELIVERY_TEST_PLAN.md) — per-platform
  delivery guarantees, release gate, scenario/evidence matrix.
- [`ANDROID_DEVICE_TEST_MATRIX.md`](ANDROID_DEVICE_TEST_MATRIX.md) — physical
  device, Doze, FCM, OEM, Keystore test procedure.
- [`SYNC_CONTRACT.md`](SYNC_CONTRACT.md) — conflict, ordering, retry, idempotency.
- [`SECURITY_THREAT_MODEL.md`](SECURITY_THREAT_MODEL.md) — controls and residual risks.
- [`OBSERVABILITY.md`](OBSERVABILITY.md) — inventory, schema, runbook.
- [`../deploy/README.md`](../deploy/README.md) — deployment, backup/restore,
  secrets, push/VAPID rotation.

## Historical/detail checklists (non-authoritative for release status)

These remain useful for implementation detail and history, but may contain
stale progress claims that are superseded by this checklist:

- ../TODO.md
- CROSS_PLATFORM_TODO.md
- EGUI_AND_ANDROID_TODO.md
- LEPTOS_FRONTEND_TODO.md
- CBOR_PLAN.md
- ALARM_CLOCK_ANIMATION_TODO.md
- PARITY.md

## Release blockers

- [ ] Execute the Android physical-device matrix and record evidence, including
      push-disabled/network-unavailable/server-unavailable and remote-edit cases,
      and operationalize the dedicated release-validation sign-off.
- [ ] Execute desktop/browser alarm-delivery matrix rows.
- [ ] Verify network switching (Wi-Fi ↔ mobile) and intermittent connectivity
      recovery manually on desktop/Android/browser and record evidence.
- [ ] Configure a dashboard/metrics pipeline over the JSONL collector and
      local client signals, and deploy/validate collector, alert checks, and
      server log retention settings in production.
- [ ] Complete production-environment recovery drill (Docker/systemd volume,
      remote Turso/PITR, live push credentials, and actual offsite/encryption
      hook); local scripts and automated backup/restore/migration/retention tests
      are recorded in `DISASTER_RECOVERY_DRILL.md`.
- [ ] Finish physical-device Keystore fallback validation and any chosen
      fail-closed hardening.
- [ ] Re-run security review against the production TLS/proxy/logging topology.
- [ ] Confirm CI green on the release commit and approved release signing.
