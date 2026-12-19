# Untamo Android host

Gradle/Kotlin GameActivity host for the shared `untamo-egui` / `untamo-core`
Rust crates (eframe 0.38 + wgpu Vulkan).

## Build and install (emulator)

```bash
export ANDROID_HOME="$HOME/Android/Sdk"
export ANDROID_NDK_HOME="$ANDROID_HOME/ndk/28.2.13676358" # or let the script auto-detect
rustup target add x86_64-linux-android aarch64-linux-android
cargo install cargo-ndk --locked

# From the repository root
./egui/scripts/build-android.sh x86_64
adb install -r egui/android/app/build/outputs/apk/debug/app-debug.apk
adb shell am start -n com.untamo.app/.MainActivity
```

`build-android.sh` accepts Android ABI names (`arm64-v8a`, `arm64-v8a x86_64`,
etc.). It runs `cargo-ndk`, copies `libuntamo_egui.so` and the NDK's
`libc++_shared.so` into `app/src/main/jniLibs/<abi>/`, and invokes Gradle.

- eframe uses `wgpu_no_default_features` plus explicit wgpu Vulkan/Metal/DX12
  features (no `glow` dependency).
- Gradle wrapper: 9.3.1
- Android Gradle Plugin: 9.1.0 (built-in Kotlin), Google Services plugin 4.4.4
- `compileSdk` / `targetSdk`: 36 (edge-to-edge enabled)
- `minSdk`: 26
- Package: `com.untamo.app`
- Native platform libraries: GameActivity, Media3 ExoPlayer 1.11.1,
  WorkManager 2.10.5, Firebase Messaging 25.1.3 (Play Services base 18.11.1).

## Background sync / FCM setup

Android **Settings → Background sync** is an opt-in, per-device switch that
registers this app session with a self-hosted `autopush-rs` deployment through
the backend's `/api/push/config` and `/api/push/subscription` endpoints. It is
hidden on desktop, off by default, and never required for alarms: local exact
alarms still ring from the on-device snapshot if push is unavailable.

1. Configure and run `back_rust` with `AUTOPUSH_ENABLED=true`, a public HTTPS
   `AUTOPUSH_ENDPOINT_URL` pointing at the `back_rust` origin, `AUTOPUSH_APP_ID`,
   VAPID key pair/subject, and `AUTOPUSH_FCM_CREDENTIALS` (a Google service
   account JSON file path/raw JSON or autopush-rs-style credential map). In
   this integrated mode `back_rust` itself serves the `/v1/fcm/{appId}/...`
   registration API and sends FCM HTTP v1 data-only wake cues; it no longer
   needs a separate autopush-rs stack. Leaving `AUTOPUSH_FCM_CREDENTIALS`
   empty keeps the external autopush-rs client mode.
2. Replace `egui/android/app/google-services.json` with the real Firebase
   Android app config for package `com.untamo.app` (enable Cloud Messaging).
   The checked-in file is a harmless placeholder with fake values; it lets the
   project build and makes Settings show an FCM-token error/unavailable state
   until replaced. Do not commit real Firebase credentials.
3. Build/install, log in, open Settings, and enable **Background sync**.

How it works:

- Enabling fetches the FCM token, calls the bridge
  (`POST {endpointBase}/v1/fcm/{appId}/registration`), registers
  `{endpoint, uaid, channelID}` with `back_rust`, and stores the autopush
  secret encrypted with an Android Keystore AES-GCM key. Partial backend
  failure rolls back the autopush UAID.
- FCM `onNewToken` queues a token update (`PUT .../registration/{uaid}`); 401/404/410
  re-registers from scratch and updates the backend subscription.
- WorkManager runs a 24 h keepalive check-in (`GET .../registration/{uaid}`)
  and a unique `untamo-push-sync` job when a bodyless wake cue arrives.
- `PushFirebaseMessagingService` accepts only data-only messages whose `chid`
  matches the stored channel and ignores any message containing a `body`.
- `untamo-push-sync` calls Rust `nativeSyncFromPush()` headlessly (no eframe):
  `untamo-core::sync_engine` fetches `/api/update` and web colors, atomically
  updates `files/untamo-egui/state.json`, and returns; WorkManager then calls
  `AlarmScheduler.sync`. A running UI is signalled to refresh (or clear its
  session on 401).
- Disabling, logging out, clearing settings, or session expiry cancels push
  workers and queues an offline-retryable cleanup (`DELETE` backend
  subscription + best-effort autopush UAID delete) using the encrypted stored
  registration until cleanup succeeds.
- When opt-in is off no registration/keepalive/sync jobs or push network calls
  are scheduled; the Settings panel only reads `/api/push/config` when opened
  to show availability.

## Host bridge (`MainActivity.kt`)

- Loads `libuntamo_egui.so`; Rust exports `android_main(app)`.
- Edge-to-edge: forwards system bar, cutout, and IME insets (in dp) to Rust via
  JNI (`nativeSetInsets`), which adjusts nav/content margins and toast position.
- IME: winit 0.30.13 drops GameActivity `TextEvent`s, so `MainActivity`
  overrides `stateChanged` and forwards the full text/selection state to Rust
  (`nativeOnImeState`). Rust keeps the focused egui `TextEdit` value and cursor
  synchronized and calls back into `setImeState` (JNI) to seed GameActivity's
  `InputConnection` with the focused field text, selection, and password input
  type.
- Back: `OnBackPressedCallback` (with `enableOnBackInvokedCallback=true`) sends
  `nativeRequestBack`; Rust closes the top modal/popover/route-history entry or
  asks the host to move the task to the background when at the root.
- Camera: `requestCameraPermission()` launches the runtime `CAMERA` prompt and
  `nativeOnCameraPermission(granted)` resumes/fails the shared `camera-rs`
  scanner (Camera2 backend).
- Storage: Rust receives the app's internal files directory via
  `AndroidApp::internal_data_path` and stores state/audio under
  `files/untamo-egui/`.

## Current status / limits

- Verified on an x86_64 API 35 emulator: install/launch with wgpu Vulkan
  (llvmpipe), login/register UI, soft keyboard text entry and password masking,
  device selection, alarm create/list, Back navigation/backgrounding, runtime
  camera permission and Camera2 preview via `camera-rs`, state restore across
  process restart, Media3 Opus preview/alarm-loop playback with foreground
  notification, exact AlarmManager scheduling, background alarm firing from a
  killed app process (foreground audio service + high-priority notification),
  and alarm deep-link launch into PlayAlarm from both cold start and
  `onNewIntent`.
- **Background sync / push (opt-in):** Settings shows the Android-only
  Background sync section with Off/Enabling/On/Error/Unavailable states,
  server-capability checks, enable/disable/retry, and last-synced time.
  Verified on the emulator with server push disabled (`Unavailable`), placeholder
  Firebase config (`Error: FCM token unavailable`, Retry), and no crash/logout
  cleanup wiring. Real end-to-end FCM delivery requires a real
  `google-services.json`, a Firebase project, and either integrated
  `back_rust` FCM credentials or an external autopush-rs stack, which were not
  available in this environment.
- Default server on Android is `http://10.0.2.2:3001` (host loopback from the
  emulator). On physical devices change it in **Server Location** to the LAN
  address of `back_rust`. Cleartext HTTP is enabled for local/LAN servers.
- **Audio:** Android fetches and caches `.opus` tracks and plays them through
  Media3 ExoPlayer in a foreground `mediaPlayback` `Service`
  (`AudioPlaybackService`). The player uses `USAGE_ALARM`, requests audio focus
  (best-effort when starting from an exact-alarm broadcast), holds a local wake
  lock while playing, supports looping/volume, and posts an ongoing playback
  notification with a Stop action. Preview playback and alarm looping are wired
  to the shared `AudioHandle`.
- **Exact alarms:** `AlarmScheduler` asks Rust (`nativeComputeNextAlarm`, using
  the same `time_to_next_alarm_at` logic as the foreground watcher) for the
  earliest active alarm for the current device, persists a snapshot, and uses
  `AlarmManager.setExactAndAllowWhileIdle` (`USE_EXACT_ALARM`, with exact-alarm
  fallback). It reschedules on app state saves, `BOOT_COMPLETED`, `TIME_SET`,
  `TIMEZONE_CHANGED`, and package replacement. `AlarmReceiver` starts the
  foreground alarm audio service (using the cached tune bytes), posts a
  high-priority alarm notification with full-screen intent, and launches the
  activity with an alarm deep-link extra that routes Rust directly to
  `PlayAlarm`. Notification taps deliver the same deep link via `onNewIntent`.
- **Still planned:** WorkManager baseline periodic refresh/offline queue (alarm
  snapshot resync independent of push), notification type mapping and reminder
  channels, lock-screen full-screen-intent validation and exact-alarm rationale
  UI, release/ABI packaging and signing, and real-device FCM/Doze verification
  (see `EGUI_AND_ANDROID_TODO.md`).
- Debug x86_64 builds are large; release x86_64/arm64 builds were not packaged
  in this slice.
