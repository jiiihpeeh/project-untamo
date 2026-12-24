# Documentation

The authoritative release-status entry point is
[`RELEASE_READINESS.md`](RELEASE_READINESS.md). Other TODO/checklist files below
remain implementation detail/history and are not release claims.

- [`RELEASE_READINESS.md`](RELEASE_READINESS.md) — single capability checklist separating implemented, automated-tested, device/manual evidence, and limitations.
- [`PARITY.md`](PARITY.md) — egui desktop/Android parity ledger and intentional differences from the archived TypeScript reference.
- [`CBOR_PLAN.md`](CBOR_PLAN.md) — native CBOR HTTP/WebSocket transport plan and verification status.
- [`EGUI_AND_ANDROID_TODO.md`](EGUI_AND_ANDROID_TODO.md) — desktop/Android implementation checklist, push design, and remaining verification items.
- [`LEPTOS_FRONTEND_TODO.md`](LEPTOS_FRONTEND_TODO.md) — Leptos web frontend parity status and remaining polish notes.
- [`ALARM_CLOCK_ANIMATION_TODO.md`](ALARM_CLOCK_ANIMATION_TODO.md) — transform-only cartoon animation plan for the alarm clock SVG on egui and web (low-memory sprite/rig approach).
- [`CROSS_PLATFORM_TODO.md`](CROSS_PLATFORM_TODO.md) — remaining reliability, parity, push, release, and verification TODO (platform coverage expansion excluded).
- [`ALARM_DELIVERY_TEST_PLAN.md`](ALARM_DELIVERY_TEST_PLAN.md) — alarm-delivery guarantees, scenario matrix, and release gate.
- [`SYNC_CONTRACT.md`](SYNC_CONTRACT.md) — synchronization authority, conflict resolution, retries, and idempotency rules.
- [`SECURITY_THREAT_MODEL.md`](SECURITY_THREAT_MODEL.md) — security assets, trust boundaries, controls, and residual risks.
- [`ANDROID_DEVICE_TEST_MATRIX.md`](ANDROID_DEVICE_TEST_MATRIX.md) — repeatable physical-device, Doze, FCM, and OEM test matrix.
- [`OBSERVABILITY.md`](OBSERVABILITY.md) — signal inventory, structured event schema, and reliability alert runbook.
- [`DISASTER_RECOVERY_DRILL.md`](DISASTER_RECOVERY_DRILL.md) — recorded backup/restore drill, timings, and limitations.

Platform-specific build notes live in [`../android/README.md`](../android/README.md)
and [`../web/README.md`](../web/README.md).
