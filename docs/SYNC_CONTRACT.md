# Synchronization contract

Status: implemented contract for `REVIEW_TODO.md` **P0.2**  
Last updated: 2026-12-24

This document defines how alarm state converges between the backend and web,
desktop, and Android clients. Rules live in `core/src/domain/sync.rs`,
`core/src/sync_engine.rs`, client update handlers, and
`backend/src/http/handlers/alarms.rs`.

## Authority and state model

The backend is authoritative for persisted alarm state. Clients keep a local
snapshot for offline use and reconcile against `/api/update`.

Alarm fields used by synchronization:

- **`id`**: server-issued identifier, except offline inserts carry a stable
  local id ending in `OFFLINE` until acknowledged.
- **`modified`**: server-assigned ordering timestamp in milliseconds. The
  server ignores client-supplied `modified` values for ordering and issues a
  strictly increasing timestamp per alarm:
  - create uses server `now_ms()`;
  - update computes `max(now_ms(), previous_modified + 1)` atomically in SQL.
- **`fingerprint`**: client/device identifier used for diagnostics and preserved
  through the server; it is not an authorization boundary.
- **`offline`**: local-only pending flag, forced to `false` before sending to
  the server.

## Server rules

- **Create** assigns a new ULID when `id` is empty.
- **Idempotent offline create**: a non-empty, 1–64 character ASCII-alphanumeric
  `id` in the request acts as a per-user client idempotency key stored in
  `alarms.ClientKey`; the server still assigns a new ULID. Replaying the same
  `POST /api/alarm` for the same user returns the original alarm without
  creating a duplicate or rebroadcasting.
- **Update** is an atomic full-alarm `PUT` keyed by `(id, user)` that returns
  the assigned monotonic `modified` value. A missing owned alarm returns `404`.
- **Delete** is unconditional for the owning user and removes the row; there
  are no tombstones.
- Mutations broadcast over `/action` after database success and push
  notifications are hints. Broadcasts exclude the originating session;
  clients apply their own HTTP response locally, while other clients normally
  receive the WebSocket event.
- WebSockets are best-effort and have no replay log. Reconnect/refresh must
  reconcile with `GET /api/update`, which is the final recovery path for missed
  or out-of-order notifications.

## Client reconciliation rules

Implemented once in `core/src/domain/sync.rs` and used by both native and web
clients:

1. **Server event / snapshot (`server_alarm_should_replace`)**:
   - A local pending edit (`offline = true`) wins when its `modified` is greater
     than or equal to the incoming server value.
   - Otherwise the incoming server alarm replaces the local alarm when
     `incoming.modified >= local.modified`.
   - Older duplicates and stale broadcasts are ignored (idempotent).
   - An unknown alarm id is inserted.
2. **Response to this client's edit (`alarm_response_should_replace`)**:
   - If local state still has the attempted `modified`, the server response is
     accepted even when client and server clocks disagree.
   - If another device's newer update already replaced the alarm, the late
     response is ignored. If the alarm was deleted, an edit response is ignored
     rather than resurrecting it.
3. **Poll merge (`merge_server_alarms`)**:
   - Server list is authoritative except for pending local offline edits whose
     `modified` is at least the server copy; those stay visible and are queued
     for `PUT`.
   - Local offline inserts (`id` ending in `OFFLINE`) are always preserved and
     queued for `POST`.
   - Server absence means delete: stale local alarms, including a local offline
     edit of an alarm deleted on the server, are removed. Offline deletion is
     not supported and therefore cannot conflict.
4. **Delete events** remove the alarm by id idempotently; deleting an unknown id
   is a no-op.

## Conflict matrix

| Situation | Resolution | Verification |
| --- | --- | --- |
| Two online devices edit the same alarm | Server serializes writes and assigns increasing `modified`; clients keep highest and ignore late stale responses | Unit tests + monotonic backend update test |
| Duplicate WebSocket event / HTTP retry | Same or older `modified` is ignored; updates are idempotent | `stale_and_duplicate_server_events_are_idempotent`, sequence property tests |
| Offline edit vs newer server edit | Newer server copy wins; local edit cleared | `merge_server_alarms` tests |
| Offline edit newer than (or tied with) server edit | Pending local edit kept, displayed, and flushed with `PUT` | `offline_edit_survives_merge_if_not_older_than_server` |
| Offline edit vs server delete | Server delete wins (no tombstones) | `merge_preserves_offline_inserts_and_server_delete_wins` |
| Offline create retried after lost response | Stable local id is reused as idempotency key; backend returns existing alarm | Backend replay test + core sync test |
| Two alarms edited out of order / duplicated | Per-alarm highest `modified` wins; event order convergence property | `server_event_sequences_converge_regardless_of_order_and_duplicates` |
| Notification/broadcast after alarm deleted | Delivery validation rejects the stale occurrence | Android stale-occurrence tests |
| Timezone change while offline | Sync transfers alarm fields unchanged; wall-clock recurrence is resolved locally at display/ring time | Core DST tests + platform timezone scenario |

## Retry and failure semantics

- `GET /api/update` and full-alarm `PUT` are safe to retry at any time.
- Offline `POST` carries the same local id on every retry; a lost success
  response can therefore be recovered without creating a duplicate alarm.
- Failed offline edits/inserts remain marked `offline = true` and are retried by
  the next baseline/push sync or foreground refresh; successful items are
  removed from the pending queue and replaced with the server copy.
- A `401` during sync clears the session/snapshot rather than retrying forever.
- Network failures are retryable; malformed/non-retryable errors surface as
  sync errors and leave pending offline items intact for inspection/retry.
- The client applies server events only when they supersede local state, so
  duplicate or stale delivery cannot regress state.

## Known limitations

- Conflict resolution is whole-alarm last-writer-wins, not field-level merge.
- Offline edit ordering compares client-supplied timestamps against
  server-issued timestamps; substantial clock skew can affect which offline
  edit wins a conflict.
- Deletions have no tombstone, so an offline edit of a deleted alarm is dropped
  and offline delete is not supported.
- A `401` during sync clears the session and local snapshot, including pending
  offline edits; preservation/warning behavior for unsynced changes across
  reauthentication is not yet decided or covered by a test.
- Device removal while that device has pending offline edits/inserts is not yet
  specified or covered by tests.
- WebSocket delivery is not durable; `/api/update` polling/reconnect remains
  required for eventual convergence; reconnect lifecycle behavior is tracked
  under `REVIEW_TODO.md` P1.4.
- Multi-client WebSocket end-to-end concurrency is not yet automated; ordering
  rules are covered by pure/property tests, handler-level two-session tests, and
  the WebSocket hub tests. Live multi-client convergence tests remain open.

## Verification

```sh
(cd core && cargo test)
(cd backend && cargo test --test untamo)
```

`core/src/domain/sync.rs` includes property tests for event order/duplicate
convergence, merge idempotency, offline edit precedence, and unique alarm ids.
