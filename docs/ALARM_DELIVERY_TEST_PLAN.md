# Alarm delivery guarantees and verification matrix

Status: living test plan for `REVIEW_TODO.md` **P0.1**  
Last updated: 2026-12-24

This document defines what each client promises for alarm delivery, maps every
required scenario to automated or device verification, and defines the release
gate. A capability is not considered verified until its row has evidence.

## Shared scheduling rules

These rules live in `core/src/domain/alarm_time.rs` and are shared by the
clients where noted below.

- **Occurrence calculation** uses local wall-clock time for once, daily, weekly,
  and yearly alarms. `next_alarm_timestamp_at` always returns a strictly future
  timestamp for scheduling.
- **Late polling / catch-up window:** `next_alarm_due_ms` treats an occurrence
  in `[now - 60s, now + 500ms]` as due. This lets a one-second polling tick land
  just before or slightly after the target without skipping the alarm.
- **Superseded occurrences:** if `alarm.modified >= due`, that occurrence is
  treated as handled or replaced by an edit and is not caught up again.
- **After the catch-up window:** a missed occurrence advances to the next one;
  it is not replayed hours later.
- **DST spring-forward gap:** a nonexistent wall time resolves to the first
  valid local time (for example, 02:30 in a 02:00–03:00 gap resolves to 03:00).
  The following day returns to the requested 02:30 rather than remaining at
  03:00.
- **DST fall-back overlap:** the first (earlier) occurrence of an ambiguous
  local time is used. The repeated occurrence does not ring a second time.
- **Snooze:** a snooze press schedules five minutes after the latest press, using
  the existing 30-minute batched-snooze rule; the snooze timestamp wins over a
  later regular occurrence while active.
- **Offline:** delivery uses the persisted snapshot and does not require a
  reachable server. Server updates cannot reach a fully offline client until it
  reconnects.
- **Edits/deletes:** the next schedule recalculation must drop disabled or
  deleted alarms and adopt edited times; stale work must not ring a removed or
  changed occurrence.

## Platform guarantees and limits

### Web (`web/`, Leptos/PWA)

- Alarms ring **only while the tab or installed PWA is running**. Closing the
  browser/app removes the local alarm scheduler.
- Web Push is a synchronization hint only: the service worker caches updates
  for the next launch and notifies open clients. It never rings an alarm while
  the app is closed.
- The one-second tick uses the shared 60-second catch-up window. A delayed or
  throttled tick can therefore ring a recent occurrence instead of advancing to
  the next day. Delays beyond 60 seconds are missed.
- A rung occurrence is recorded by alarm id and due timestamp for the lifetime
  of the page, preventing an immediate re-ring after dismissing or navigating
  away during the catch-up window. The history clears with the session.
- Background tabs may be throttled or suspended by the browser/OS; this is
  best-effort and must be verified in real browsers.

### Desktop Linux (`native-gui/` + `untamo --scheduler`)

- While the GUI, hidden tray process, or detached `--scheduler` process is
  alive, active alarms for the current device ring from the persisted snapshot,
  including when the server is unreachable.
- XDG autostart starts the background watcher at login. The process is still a
  user-session process, not a system service: logout/shutdown ends it, and the
  next login is required to resume.
- Forward clock jumps/suspend-resume keep the pending deadline so an alarm that
  elapsed while suspended rings on wake. Backward jumps and timezone/DST offset
  changes recompute the schedule.
- Explicit **Quit** hands off to the detached `--scheduler` process, which
  relaunches the app in ring mode when due. If that process is killed externally
  (or the session ends), delivery resumes on the next app/autostart launch.
- Starting inside the 60-second catch-up window rings the recent missed
  occurrence once; edits and already-rung occurrences are skipped.
- Windows/macOS desktop delivery is outside the supported guarantee for this
  release.

### Android (`android/` + shared Rust scheduler)

- Active alarms for the current device are scheduled through `AlarmManager`
  using exact `setExactAndAllowWhileIdle` when exact-alarm permission is
  available, otherwise the `setAndAllowWhileIdle` fallback.
- Boot, time, timezone, and package-replaced broadcasts recompute the schedule.
- A user force-stop, disabled alarm/notification permission, revoked exact
  alarm permission, or aggressive OEM battery restriction can delay or prevent
  firing. Battery-optimization guidance is part of the UI, but the behavior must
  be verified on physical devices.
- Baseline WorkManager (15 minutes) and opt-in FCM/push only synchronize the
  snapshot and reschedule `AlarmManager`; they are not alarm triggers.
- Start/boot/sync uses the shared catch-up window. If an occurrence was already
  fired, its `(alarm id, due timestamp)` is remembered so a later sync does not
  re-register the same occurrence. An occurrence missed by more than 60 seconds
  advances to the next one.
- Alarm broadcasts, notification actions, and notification launches carry the
  scheduled due timestamp. They are ignored unless the alarm is still active for
  the current device and the due timestamp still matches a persisted occurrence;
  stale intents after delete, edit, snooze, stop, or device switching are rejected.
- Native Rust tests cover the bridge calculations; end-to-end firing still
  requires emulator and physical-device evidence.

## Scenario matrix

Status values:

- **Automated** — automated evidence exists in the repository.
- **Partial** — unit/logic coverage exists, but required end-to-end evidence
  (client + OS/device) is still missing.
- **Manual** — requires a recorded physical-device/browser run.
- **Gap** — no sufficient behavior or verification exists yet.

### Shared calculation and scheduling

| ID | Scenario | Required evidence | Status / current coverage |
| --- | --- | --- | --- |
| C01 | Once/daily/weekly/yearly boundary, weekday bits, Sunday | Unit tests for next occurrence | **Automated** — `core/src/domain/alarm_time.rs` tests |
| C02 | Snooze becomes due and takes precedence | Unit tests for due window and next time | **Automated** — `due_window_includes_upcoming_snooze`, `recent_snooze_fires_after_five_minutes` |
| C03 | Spring-forward gap keeps requested wall time next day | IANA-zone unit test | **Automated** — `daily_alarm_recovers_wall_time_after_spring_forward_gap`, `weekly_alarm_preserves_wall_time_across_dst` |
| C04 | Fall-back ambiguity rings once and advances deterministically | IANA-zone unit test | **Automated** — `daily_alarm_uses_first_occurrence_of_fall_back_ambiguity` |
| C05 | Late recurring tick within catch-up window still fires once | Unit test | **Automated** — `due_window_catches_late_recurring_occurrence_once`, web wasm `due_window_recovers_late_recurring_alarm_once` |
| C06 | Missed occurrence older than catch-up window is skipped | Unit test | **Automated** — `past_once_alarm_is_not_caught_up_after_grace_window`, core late-window test |
| C07 | Edited/dismissed occurrence is not caught up again | Unit test | **Automated** — `due_window_has_short_look_ahead_and_skips_superseded_occurrence`, watcher test |
| C08 | Exact occurrence time never returns a past/equal timestamp for future scheduling | Unit test | **Automated** — `next_timestamp_is_strictly_future_at_exact_occurrence` |
| C09 | Scheduler ignores other devices/inactive alarms and picks earliest | Unit tests | **Automated** — native `alarm_bridge`/`scheduler` tests |
| C10 | Alarm calculation works without network | Unit tests + offline client scenario | **Partial** — core and bridge tests; device runs still required |

### Desktop Linux

| ID | Scenario | Required evidence | Status / current coverage |
| --- | --- | --- | --- |
| D01 | Alarm rings while GUI is focused or hidden in tray | Manual run with persisted alarm | **Manual** |
| D02 | Autostart at login after reboot starts background watcher | Recorded desktop-environment run | **Manual** |
| D03 | Suspend/resume past due time rings on wake | Recorded suspend/resume run | **Manual** |
| D04 | Backward clock jump and timezone/DST change recompute | Automated watcher test + manual OS clock/TZ run | **Partial** — `timezone_change_recomputes_scheduled_alarm` and core DST tests |
| D05 | Explicit Quit hands off to `--scheduler` and relaunches in ring mode | Manual process handoff run; lock tests | **Partial** — lock tests, scheduler catch-up test; end-to-end manual |
| D06 | App/process restart inside catch-up window rings recent occurrence once | Automated selection test + manual restart | **Partial** — `watcher_selects_recent_missed_alarm_until_rung_is_tracked`, `recent_missed_alarm_is_selected_for_catch_up` |
| D07 | Server unreachable still rings persisted alarm | Automated app test + manual offline run | **Partial** — `offline_persisted_alarm_rings_while_session_is_not_valid` |
| D08 | Edit, disable, delete, and snooze update pending schedule | Scheduler invalidation tests + recorded UI run | **Partial** — `scheduled_alarm_is_invalidated_when_alarm_changes_or_device_changes`, watcher tests |
| D09 | Duplicate GUI/scheduler instances cannot double-ring | Automated lock tests + manual handoff | **Partial** — `gui_lock_is_visible_to_scheduler_and_released_on_drop`, `scheduler_lock_prevents_duplicate_instances` |
| D10 | Denied/unavailable audio or notification path still rings visibly | Manual failure-path run | **Manual** |

### Android

| ID | Scenario | Required evidence | Status / current coverage |
| --- | --- | --- | --- |
| A01 | Alarm fires foreground, backgrounded, and from killed process | Emulator + physical device log/timing record | **Partial** — API 29 emulator background fire logged `alarm_fired` with 8-9 ms lateness, foreground audio service and notification actions; physical pending |
| A02 | Reboot/time/timezone/package-replaced reschedules alarms | Emulator/broadcast run + physical device run | **Partial** — receivers implemented; physical pending |
| A03 | Doze and OEM battery restrictions measured | Timestamped physical-device runs | **Manual** |
| A04 | Start/boot/sync catches up a recent missed occurrence once | Rust bridge tests + emulator + physical run | **Partial** — `catch_up_schedules_recent_missed_occurrence_but_future_mode_does_not`; device pending |
| A05 | Already-fired occurrence is not rescheduled by later sync | Rust bridge test + device log showing no duplicate | **Partial** — strict-future bridge test and Kotlin fired-occurrence guard; device pending |
| A06 | Stale alarm broadcast or stale notification Snooze/Stop/launch after edit/delete is rejected | Race/device test | **Partial** — Rust occurrence validation tests plus Kotlin validation of fire/action/launch against snapshot/due; device race test pending |
| A07 | 15-minute baseline sync flushes offline edits and reschedules | Emulator + physical run with app backgrounded | **Partial** — API 29 emulator WorkManager baseline sync ran `status=ok` and rescheduled exact alarms; offline-queue flush/device background run pending |
| A08 | Real FCM/autopush wake-up in background, killed, and Doze | Real Firebase/autopush credentials + device timing | **Gap** — no real FCM end-to-end evidence yet |
| A09 | Exact-alarm permission denied falls back; notification/audio denials remain visible | Manual permission matrix | **Partial** — fallback code exists; physical pending |
| A10 | Foreground alarm audio, lock-screen/full-screen notification, channel importance | Emulator + physical device run | **Partial** — API 29 emulator audio focus/foreground service, notification channel + Snooze/Stop, and headless Snooze reschedule verified; physical pending |
| A11 | Keystore state/token encryption and fallback path | Device storage/log verification | **Partial** — API 29 emulator `state.json` token fields stored as Keystore `enc:...` ciphertext; physical fallback pending |
| A12 | Local alarm fires with push disabled, network unavailable, and server unreachable | Device runs with Background sync off, airplane mode, and backend stopped | **Partial** — API 29 emulator without Play services fired a background AlarmManager alarm; airplane-mode/server-unreachable runs pending |
| A13 | Alarm modified/disabled/deleted on another device while target offline/background | Device run + stale-intent rejection checks | **Partial** — shared sync/stale-intent tests and API 29 emulator remote-edit reschedule; physical evidence pending |

### Web

| ID | Scenario | Required evidence | Status / current coverage |
| --- | --- | --- | --- |
| W01 | Open tab/PWA rings for daily/weekly/once alarm | Browser run + wasm/shared tests | **Partial** — headless Chrome E2E rings an offline-created alarm from cached state/audio; real-browser/device run pending |
| W02 | One-second tick landing after target still rings recurring alarm | Automated wasm/core test | **Automated** — `due_window_recovers_late_recurring_alarm_once` |
| W03 | Dismissing/navigating during catch-up window does not immediately re-ring | Browser run + rung-history unit coverage | **Partial** — rung-history helper tested and headless E2E verifies offline turn-off persists across reload without re-ring; real-browser run pending |
| W04 | Snooze/catch-up precedence and 5-minute ring | Browser run + core tests | **Partial** — core snooze tests; browser snooze run pending |
| W05 | Background tab throttling/suspension behavior recorded | Real browser run with timestamps | **Manual** |
| W06 | Closed tab/installed app does not ring locally; Web Push only refreshes cache | Browser PWA run with push credentials | **Manual** — limitation documented; push run pending |
| W07 | Local cached alarm still rings while server is offline | Browser offline run | **Partial** — headless Chrome E2E offline ring + cached WAV audio playback/turn-off/upload passed; real-browser run pending |
| W08 | Alarm edit/delete/toggle and server update while pending are applied | Browser run | **Manual** |
| W09 | Notification permission/autoplay restrictions produce a visible fallback | Browser permission run | **Manual** |

### Cross-client / platform events

| ID | Scenario | Required evidence | Status / current coverage |
| --- | --- | --- | --- |
| X01 | Duplicate notification/broadcast/event does not double-ring | Platform-specific run + regression test | **Partial** — web rung history + Android fired guard; device runs pending |
| X02 | Server delete/edit arriving while alarm is ringing or pending | Multi-client integration scenario | **Manual** |
| X03 | Timezone change with pending alarm across all clients | Shared DST tests + per-platform OS test | **Partial** — core tests only; OS/device pending |

## Automated verification commands

```sh
(cd core && cargo test)
(cd native-gui && cargo test)
(cd web && CARGO_TARGET_WASM32_UNKNOWN_UNKNOWN_RUNNER=wasm-bindgen-test-runner \
  cargo test --target wasm32-unknown-unknown)
```

CI already runs these suites in `.github/workflows/ci.yml`.

## Last automated verification (2026-12-24)

- `core`: `cargo test --offline` — 85 unit tests and 8 CBOR/WS transport tests
  passed; the live-backend test remained ignored as designed.
- `native-gui`: `cargo test --offline` — 142 tests passed (including snapshots,
  scheduler/watcher catch-up, DST/due-window bridge tests, log rotation,
  offline/401 refresh handling, and stale-occurrence validation).
- `web`: wasm tests under headless Firefox — 6 passed, including the late
  recurring-alarm catch-up regression. Browser smoke E2E (headless Chrome)
  passed in both CBOR and forced-JSON modes, including offline alarm
  ring/turn-off/upload, admin/owner/profile/auth flows, service-worker offline
  reload, and 390x844 mobile layout checks.
- Android compile checks: `cargo ndk -t x86_64 -P 26 check --offline --locked --lib`,
  `cargo ndk -t x86_64 -P 26 clippy --offline --lib -- -D warnings`, and
  `./gradlew compileDebugKotlin` passed. AOSP API 29 `x86_64` emulator smoke
  verified login/device selection, Keystore-encrypted token fields, WorkManager
  baseline sync, exact background alarm firing, headless Snooze, headless timer
  completion/reminder/deep link, and remote-edit rescheduling. API 30+/API 35
  images hung during boot on this host; physical-device validation remains
  pending.

These results cover the shared logic and compile paths only; the platform
manual/device rows above remain open until their evidence is recorded.

## Required release evidence

Every release candidate must record:

| Field | Value |
| --- | --- |
| Date / commit / version | |
| Automated suites run and result | |
| Desktop distro/session and scenario IDs run | |
| Android device model, API level, OEM and scenario IDs run | |
| Browser versions/PWA install state and scenario IDs run | |
| Failed/blocked scenarios and linked logs | |
| Accepted limitations and where they are documented | |

Release gate:

- [ ] All automated suites above pass.
- [ ] Every **Automated** row has a linked passing test run.
- [ ] Every P0 delivery row (C01–C08, D01–D08, A01–A05, A07, W01–W04, W06)
      passes or has a documented, product-accepted limitation.
- [ ] No open **Gap** row silently blocks delivery; each gap is fixed or linked
      to an accepted release exception.
- [ ] Physical-device results record device model, OS/API level, exact timing,
      and logs/screenshots.
- [ ] User-facing limitations (web closed-tab behavior, Android battery
      restrictions, desktop session/autostart scope) are documented in the UI
      or README.

## Known gaps to address next

1. **A08 FCM/Doze:** run a real credential end-to-end test and record delivery
   latency.
2. **Physical-device matrix:** execute A01–A13 on Pixel, Samsung, and an
   aggressive-battery OEM device, including A06 stale broadcast/action races,
   A12 push/network/server-independent local alarms, and A13 remote-edit while
   offline/backgrounded.
3. **Desktop release run:** execute D01–D10 on supported Linux desktop
   sessions, especially autostart, suspend/resume, and explicit Quit handoff.
4. **Web browser/PWA run:** verify W03–W09, including background throttling and
   the closed-tab Web Push limitation.
