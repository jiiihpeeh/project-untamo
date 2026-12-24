# Android physical-device test matrix

Status: defined; execution requires real devices and Firebase/backend push
credentials (`REVIEW_TODO.md` P1.2).  
Last updated: 2026-12-24

This matrix verifies that Android alarms, notifications, background sync, and
push work on real hardware and across OEM power-management policies. CI APK
builds are not a substitute for these runs.

## Device and build matrix

Minimum supported Android API is 26 (`minSdk = 26`); current target is API 36.

| Slot | Device class | OS/API requirement | Purpose | Required |
| --- | --- | --- | --- | --- |
| D1 | Pixel (or AOSP-like reference device) | Stock Android, current supported API (35/36) | Reference behavior, Doze, FCM, exact alarms | Yes |
| D2 | Samsung Galaxy | Current One UI / supported API | OEM lifecycle, battery policy, notification behavior | Yes |
| D3 | Aggressive-battery OEM device (Xiaomi/MIUI, OnePlus/OxygenOS, OPPO/ColorOS, or similar) | Supported API available on device | Worst-case background restrictions, autostart/battery settings | Yes |
| D4 | Lower-API device or emulator | API 26–30 range | Legacy notification channels, exact-alarm permission boundary | Recommended |
| E1 | Google Play emulator | API 35/36, `x86_64` | Repeatable smoke/regression before physical runs | Yes |

Each device must cover:

- clean install of the release candidate (uninstall first, or clear app data);
- upgrade install over the previous release with existing login/alarms/devices;
- debug build for logcat/diagnostics, and signed release build for the final
  evidence run (where release signing is configured).

Use `arm64-v8a` release APKs for physical devices; use `x86_64` for E1.

## Local emulator evidence (2026-12-24)

- **D4 / AOSP API 29 `x86_64` emulator:** debug APK installed/launched through
  the documented wgpu GLES fallback; login and device selection; Keystore
  encrypted `token`/`ws_token` fields verified as `enc:...` in `state.json`;
  WorkManager baseline sync `status=ok`; exact `AlarmManager` schedule; a
  background alarm fired with 8-9 ms logged lateness, foreground audio service,
  and notification Snooze/Stop; tapping Snooze applied the action headlessly,
  rescheduled +5 minutes, and synced to the server; a 30-second countdown
  reminder completed the timer headlessly, posted a notification, uploaded the
  finished timer, and deep-linked to the Timers screen; a remote alarm edit
  rescheduled `AlarmManager`.
- **E1 / API 35 and API 30/31 images:** boot did not complete (device stayed
  `offline`) on this host during the same run; E1 remains pending. Re-run E1
  after verifying/changing the emulator image on the validation host.

## Preconditions

- Real `android/app/google-services.json` and backend Firebase service-account
  credentials; backend `AUTOPUSH_*` configuration valid and reachable over
  HTTPS.
- A dedicated test account with at least two devices and several alarms:
  - a once alarm 2–3 minutes ahead;
  - a daily alarm at a near-future minute;
  - a snoozed alarm;
  - an alarm for another device (must not ring on the test device).
- Permissions/state recorded before each run:
  - notifications granted/denied;
  - exact alarms allowed/denied (`canScheduleExactAlarms`);
  - full-screen notification permission;
  - battery optimization `Optimized`/`Unrestricted`;
  - notification channel importance for `untamo_alarms`;
  - volume/Do Not Disturb state.
- ADB access for timestamps and diagnostics:
  ```sh
  adb shell date +%s%3N
  adb logcat -c
  adb logcat -v threadtime | tee android-$(date +%Y%m%d-%H%M%S).log
  adb shell dumpsys alarm
  adb shell dumpsys deviceidle
  adb shell dumpsys notification --noredact
  ```
- Do not commit logs containing account tokens, push secrets, or personal
  alarm labels. Redact before attaching evidence.

## Scenario checklist

IDs match `docs/ALARM_DELIVERY_TEST_PLAN.md`.

### A01 — Alarm fires foreground/background/killed

- [ ] App open and focused at due time: alarm UI/audio starts.
- [ ] Home button (background) at due time: alarm starts.
- [ ] Swipe app from recents (“killed”) at due time: alarm starts from
  `AlarmReceiver`/foreground service; notification appears.
- Record firing time and compare with due timestamp.

### A02 — Reboot/time/timezone/package-replaced rescheduling

- [ ] Schedule a near-future alarm, reboot, unlock, wait: alarm fires.
- [ ] Change device time forward/back, timezone, and DST transition; alarm
  recomputes to local wall time.
- [ ] Install an upgrade APK; scheduled alarm still fires.

### A03 — Doze and OEM battery restrictions

- [ ] With screen off, unplugged, and device idle/Doze, fire an alarm.
- [ ] Repeat after enabling restricted battery mode where the OEM provides it.
- [ ] Verify battery-optimization guidance in Settings matches actual state.
- Record delay and whether the alarm was killed, delayed, or dropped.

### A04 — Recent missed occurrence catch-up

- [ ] Create an alarm that becomes due while the app is not running, then bring
  the app/WorkManager sync back within 60 seconds.
- [ ] Verify the recent occurrence fires once instead of advancing to the next
  day.
- [ ] Wait past the 60-second catch-up window before syncing: verify it advances
  to the next occurrence without firing the stale one.

### A05 — Already-fired occurrence is not rescheduled by sync

- [ ] Let an alarm fire, dismiss/snooze it, trigger WorkManager/FCM sync within
  the catch-up window.
- [ ] Confirm the same occurrence does not ring again; only the next scheduled
  occurrence remains in `dumpsys alarm`.

### A06 — Stale broadcast/action/launch rejection

- [ ] Schedule an alarm, then edit/delete/disable it before firing; verify no
  stale ring or notification.
- [ ] While an alarm notification is visible, snooze/stop it, then retry an old
  action/tap if reproducible: verify no mutation/reopen.
- [ ] Switch current device before firing: verify the alarm does not ring on the
  wrong device.

### A07 — WorkManager baseline sync and offline queue flush

- [ ] Go offline, edit/create an alarm, come online with no app foreground.
- [ ] Confirm the 15-minute periodic job (or one-time sync) flushes the queued
  change and reschedules `AlarmManager`.
- [ ] Confirm logout clears scheduled sync/alarms appropriately.

### A08 — Real FCM/autopush wake-up delivery

- [ ] Enable Background sync with real credentials.
- [ ] Mutate state from another client while target is foregrounded: refresh
  arrives, notification not duplicated.
- [ ] Repeat backgrounded, process-killed, and screen-off/Doze.
- [ ] Record wake latency, delivery failure, token/registration errors, and
  whether WorkManager fallback recovered the change.

### A09 — Permission and fallback paths

- [ ] Deny exact-alarm permission: fallback schedules, UI explains limitation.
- [ ] Deny notification/full-screen permission: alarm still rings audibly and UI
  surfaces the limitation.
- [ ] Restrict notification channel importance: Settings shows `Limited` and
  offers the channel settings action.
- [ ] Revoke/restore network or battery settings and verify recovery.

### A10 — Audio, foreground service, notification behavior

- [ ] Alarm audio plays through the alarm stream, loops, and stops on
  snooze/stop.
- [ ] Foreground playback notification appears with expected controls.
- [ ] Lock-screen/full-screen notification and deep-link into PlayAlarm work.
- [ ] Silent/vibrate/DND modes behave as documented.

### A11 — Keystore state encryption fallback

- [ ] Fresh install: verify `state.json` token fields are encrypted (not
  readable plaintext).
- [ ] Force an unavailable/corrupt Keystore path if feasible; verify behavior is
  captured and document whether plaintext fallback occurs (known residual risk).
- [ ] Logout clears tokens and cached credentials.

### A12 — Local alarms independent of push, network, and server

- [ ] Disable Background sync or use a build without Firebase configuration;
  verify a scheduled alarm still fires from `AlarmManager`.
- [ ] Enable airplane mode / disable networking; verify a scheduled alarm still
  fires with audio and notification.
- [ ] Stop or make the backend unreachable; verify a scheduled alarm still fires
  and the stale action/launch handling behaves normally.
- [ ] Record evidence that push delivery is a sync hint only and not required
  for local alarm execution.

### A13 — Alarm modified on another device while target is offline/backgrounded

- [ ] With the target device offline/backgrounded, edit/disable/delete an alarm
  from another client.
- [ ] Bring the target online and trigger baseline/push sync; verify the next
  `AlarmManager` schedule is updated or removed.
- [ ] Retry any stale old occurrence broadcast/action and verify it is rejected;
  no stale or duplicate ring occurs.

## Evidence template

Record one row per device/scenario/build:

| Field | Value |
| --- | --- |
| Date / tester | |
| Commit / version / APK path | |
| Device model / OEM / Android API | |
| Install type (clean/upgrade) | |
| Build type (debug/release) | |
| Scenario ID | |
| Expected result | |
| Actual result | |
| Firing/push latency | |
| Pass / Fail / Blocked | |
| Evidence artifact (log/screenshot path, redacted) | |
| Notes / reproduction | |

## Release acceptance

- [ ] All required scenarios pass on D1, D2, and D3, or a failure is documented
  as a known OEM/OS limitation with user-facing guidance, including A12
  push/network/server-independent alarms and A13 remote edits while offline.
- [ ] Real FCM/autopush foreground/background/killed/Doze results are recorded
  (no longer marked gap A08).
- [ ] Latency measurements meet the product requirement for exact alarms and
  push wake-ups, or the limitation is accepted.
- [ ] Release artifacts and test results are linked in the release-readiness
  checklist.
