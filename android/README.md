# Untamo Android host

Gradle/Kotlin GameActivity host for the shared `untamo-egui` / `untamo-core`
Rust crates (eframe 0.38 + wgpu Vulkan).

## Live launcher clock icon

Launcher3-derived launchers (Pixel Launcher, Lineage/CrDroid, and other
Launcher3 forks) support the AOSP dynamic clock icon metadata:

- `res/mipmap-anydpi-v26/launcher_clock.xml` is an adaptive icon whose
  foreground `LayerDrawable` holds the static dial, separate hour/minute hand
  layers (wrapped in `RotateDrawable`s), and the center nub.
- `AndroidManifest.xml` declares `com.android.launcher3.LEVEL_PER_TICK_ICON_ROUND`,
  `HOUR_LAYER_INDEX` / `MINUTE_LAYER_INDEX` / `SECOND_LAYER_INDEX` and
  `DEFAULT_HOUR` / `DEFAULT_MINUTE` / `DEFAULT_SECOND`.
- Launchers without dynamic clock support keep using the static
  `@mipmap/ic_launcher` icon.

## Stopwatch sharing/export

The stopwatch screen exports saved sessions as CSV or XLSX through the Storage
Access Framework save dialog. On Android it also offers **Share CSV** /
**Share XLSX**: `MainActivity.shareExportFile` writes the payload to
`cacheDir/exports/`, exposes it through `androidx.core.content.FileProvider`
(authority `${applicationId}.fileprovider`, paths in `res/xml/file_paths.xml`),
and opens the system `ACTION_SEND` chooser with read-URI permission.

## Build and install (emulator)

Requires JDK 17 and an Android SDK with platform 36 and build-tools installed.
The script uses NDK `28.2.13676358` when present, otherwise the newest installed NDK.

```bash
export ANDROID_HOME="$HOME/Android/Sdk"
export ANDROID_NDK_HOME="$ANDROID_HOME/ndk/28.2.13676358" # or let the script auto-detect
rustup target add aarch64-linux-android armv7-linux-androideabi x86_64-linux-android
cargo install cargo-ndk --locked

# From the repository root: builds split APKs for arm64-v8a, armeabi-v7a,
# and x86_64 in one run.
./android/build.sh
adb install -r android/app/build/outputs/apk/debug/app-x86_64-debug.apk
adb shell am start -n com.untamo.app/.MainActivity

# Or build just one ABI (output: app-x86_64-debug.apk)
./android/build.sh x86_64
```

`android/build.sh` accepts Android ABI names (`arm64-v8a`, `arm64-v8a x86_64`,
etc.). With no ABI arguments it builds all supported ABIs at once
(`arm64-v8a armeabi-v7a x86_64`) and, with the default `ABI_SPLITS=1`, emits a
separate installable APK per ABI. It runs `cargo ndk ... build --locked --lib`, copies
`libuntamo_egui.so` and the NDK's `libc++_shared.so` into
`app/src/main/jniLibs/<abi>/`, strips debug symbols, and invokes Gradle.
`ABI_SPLITS=0` produces a single universal APK instead (`app-debug.apk`;
`app-release.apk` when signed, or `app-release-unsigned.apk` when unsigned).

### Release / arm64 packaging

```bash
# Release split APKs for all supported ABIs in one run
# (arm64-v8a, armeabi-v7a, x86_64; R8 minify + resource shrinking)
PROFILE=release ./android/build.sh

# Only specific ABIs
PROFILE=release ./android/build.sh arm64-v8a x86_64

# Android App Bundle for Play (all built ABIs inside the bundle)
PROFILE=release GRADLE_TARGET=bundleRelease \
    ./android/build.sh arm64-v8a
```

Outputs:

- `android/app/build/outputs/apk/debug/app-<abi>-debug.apk`
  (or `app-debug.apk` with `ABI_SPLITS=0`)
- `android/app/build/outputs/apk/release/app-<abi>-release.apk`
  (or `app-release.apk` with `ABI_SPLITS=0`)
- `android/app/build/outputs/bundle/release/app-release.aab`

Release builds use R8 (`isMinifyEnabled = true`, `isShrinkResources = true`)
with `app/proguard-rules.pro` keeping JNI callback names, GameActivity,
WorkManager/Room database implementations, and app components. The launcher
icon has legacy PNGs plus API 26+ adaptive icon XML with a transparent
foreground in each density.

**Signing:** create/keep a release keystore outside the repository (e.g.
`~/.android/untamo-release.jks`, never commit `*.jks`/`*.keystore`) and pass:

```bash
export UNTAMO_KEYSTORE_PATH="$HOME/.android/untamo-release.jks"
export UNTAMO_KEYSTORE_PASSWORD='...'
export UNTAMO_KEY_ALIAS='untamo'
export UNTAMO_KEY_PASSWORD='...'
PROFILE=release ./android/build.sh arm64-v8a
```

If `UNTAMO_KEYSTORE_PATH` is unset or the file is missing, release builds fall
back to the Android debug signing config (`~/.android/debug.keystore`, alias
`androiddebugkey`, password `android`) so local release APKs are installable.
Production/Play releases must configure a dedicated release key as above;
never ship debug-signed artifacts.

**Versioning:** `android/version.properties` holds `VERSION_CODE` and
`VERSION_NAME` (currently `1` / `0.1.0`). Override per build with
`UNTAMO_VERSION_CODE` / `UNTAMO_VERSION_NAME` environment variables or
`-PuntamoVersionCode=... -PuntamoVersionName=...`; bump `versionCode`
monotonically for every release.

**ABI splits:** `ABI_SPLITS=1` is the default for both debug and release
builds and enables Gradle ABI splits for every ABI present in `jniLibs`.
`ABI_SPLITS=0` produces one universal APK instead. `arm64-v8a` is the required
release ABI, `armeabi-v7a` is optional, and `x86_64` is for the emulator; with
no ABI arguments the script builds all three at once.

### Platform versions

- eframe uses `wgpu_no_default_features` plus explicit wgpu Vulkan/Metal/DX12
  features (no `glow` dependency).
- Gradle wrapper: 9.3.1
- Android Gradle Plugin: 9.1.0 (built-in Kotlin), Google Services plugin 4.4.4
- `compileSdk` / `targetSdk`: 36 (edge-to-edge enabled)
- `minSdk`: 26
- Package: `com.untamo.app`
- Native platform libraries: GameActivity, Media3 ExoPlayer 1.11.1,
  WorkManager 2.10.5, Firebase Messaging 25.1.3 (Play Services base 18.11.1).

## CBOR wire transport

Native egui/Android API and WebSocket traffic prefers CBOR
(`application/cbor`, WebSocket subprotocol `untamo.cbor`) when `backend`
supports it. JSON remains the server default for web/legacy clients, and the
native client automatically falls back to JSON for older servers and external
JSON-only autopush/FCM bridge deployments (Google FCM HTTP v1/OAuth remain JSON).
Binary captcha/audio endpoints are returned as CBOR byte strings when
negotiated; `/ping` returns CBOR `null`. Debug builds log `wire HTTP ...` /
`wire WS ...` lines (tracing target `untamo_wire`) to logcat with the route,
encoding (`cbor`/`json`), status, content type, and byte sizes; release builds
omit them.

## Background sync / FCM setup

Android **Settings → Background sync** is an opt-in, per-device switch that
registers this app session with the backend's push bridge through
`/api/push/config` and `/api/push/subscription`. It is hidden on desktop, off by
default, and never required for alarms: local exact alarms still ring from the
on-device snapshot if push is unavailable.

The Android and backend push plumbing is already implemented. The local
gitignored `android/app/google-services.json` currently contains the fake
placeholder (`untamo-placeholder`), and push stays disabled until the steps
below are completed with real Firebase credentials and backend settings.

### 1. Firebase project and Android app

1. Create or select a project in the Firebase Console.
2. Add an Android app whose package name is exactly `com.untamo.app`. A SHA-1
   fingerprint is not required for basic FCM.
3. Ensure the **Firebase Cloud Messaging API (V1)** is enabled for the project.
   The backend uses FCM HTTP v1 with a service account, not a legacy server key.
4. Download the Android `google-services.json` and replace
   `android/app/google-services.json`. This file is gitignored; never commit
   real Firebase credentials. The checked-in
   `android/app/google-services.json.example` is only a fake placeholder for
   builds and tests without Firebase.
5. In the same Firebase project, open **Project settings → Service accounts →
   Generate new private key** and save the service-account JSON outside the
   repository (for example `/etc/untamo/firebase-service-account.json`, mode
   `0600`).

`google-services.json` configures the Android client; the service-account JSON
authenticates the backend. Both must belong to the same Firebase project.

For local builds without Firebase, the placeholder can still be used:

```bash
cp android/app/google-services.json.example android/app/google-services.json
```

Gradle configures with the placeholder, but Settings reports FCM
unavailable/error until it is replaced with real config.

### 2. Generate VAPID keys

The backend requires a stable VAPID P-256 key pair even when only Android FCM
push is used. One option:

```bash
npx web-push generate-vapid-keys --json
```

Keep the generated public/private keys stable across restarts and store them
with the backend secrets. Rotating VAPID keys invalidates existing browser
subscriptions; Android devices must disable/re-enable Background sync to
re-register through the bridge.

### 3. Backend configuration

Set these in `backend/.env` or the deployment environment (`deploy/.env` for the
reference Compose/systemd deployments):

```env
APP_URL=https://alarm.example.com

AUTOPUSH_ENABLED=true
AUTOPUSH_ENDPOINT_URL=https://alarm.example.com
AUTOPUSH_APP_ID=untamo
AUTOPUSH_VAPID_PUBLIC_KEY=<publicKey>
AUTOPUSH_VAPID_PRIVATE_KEY=<privateKey>
AUTOPUSH_VAPID_SUBJECT=mailto:admin@example.com
AUTOPUSH_PUSH_TTL_SECONDS=300

AUTOPUSH_FCM_CREDENTIALS=/etc/untamo/firebase-service-account.json
AUTOPUSH_FCM_BASE_URL=https://fcm.googleapis.com
AUTOPUSH_FCM_REGISTRATION_TTL_DAYS=60
```

- `AUTOPUSH_ENDPOINT_URL` must be the backend's public HTTPS origin with no path,
  query, or fragment. In this integrated mode the backend itself serves
  `/v1/fcm/{appId}/...` and `/wpush/v2/...`, so the reverse proxy/TLS endpoint
  must route those paths to the backend. Leaving `AUTOPUSH_FCM_CREDENTIALS`
  empty instead keeps the external autopush-rs client mode.
- For local/emulator testing, expose the backend through an HTTPS tunnel
  (`cloudflared`, `ngrok`, etc.) and use that origin. `http://10.0.2.2:3001` can
  be used for local API login but is not a valid `AUTOPUSH_ENDPOINT_URL`.
- `AUTOPUSH_FCM_CREDENTIALS` accepts a JSON file path, raw service-account JSON,
  or an autopush-style app-id map:

  ```env
  AUTOPUSH_FCM_CREDENTIALS={"untamo":{"project_id":"your-project-id","credential":"/path/to/service-account.json"}}
  ```

  The `AUTOEND__FCM__SERVER_CREDENTIALS` alias is also accepted.
- In Docker, mount the service-account JSON read-only into the container and
  point `AUTOPUSH_FCM_CREDENTIALS` at the in-container path.
- The backend needs outbound HTTPS access to `oauth2.googleapis.com` and
  `fcm.googleapis.com`.
- Do not commit `.env`, `google-services.json`, the service-account JSON, or
  VAPID private keys. Keep the service-account file mode `0600`.

Restart the backend and check its logs for configuration errors (the backend
logs `autopush push disabled: invalid configuration` and serves
`enabled: false` if validation fails). A logged-in `GET /api/push/config`
should return `enabled: true` plus `endpointBase`, `appId`, and
`vapidPublicKey`; server credentials are never exposed.

### 4. Build, install, and enable

Because `google-services.json` is packaged into the APK, rebuild and reinstall
after replacing it:

```bash
./android/build.sh          # debug
# or
PROFILE=release ./android/build.sh
```

Use a physical device or emulator image with Google Play services (for example
a **Google APIs** or **Google Play** AVD, not a plain AOSP image).

1. Sign in against the public HTTPS backend.
2. Open **Settings → Background sync**; it should show **Off**.
3. Tap **Turn On**. The app obtains an FCM token, registers with
   `/v1/fcm/untamo/registration`, saves the backend subscription, and shows
   **On**.

If the status is **Unavailable**, the server reports push disabled/invalid or
Google Play services/Firebase is not configured for the build. If it shows
**Error**, read the message in Settings and inspect `UntamoPush` logcat output:

```bash
adb logcat -s UntamoPush
```

### 5. Verify delivery

- Owner `GET /admin/push-status` (using the `token` and `adminToken` headers)
  should report `enabled: true`, `integratedFcm: true`, and `configErrors: 0`.
  After one device enables Background sync, `bridgeUsers`/`bridgeChannels` and
  `subscriptions` should increment; after a wake-up delivery,
  `deliverySuccesses` advances.
- Trigger a test by changing an alarm, timer, or other synced state from a
  **different session/device**. The backend excludes the originating session,
  so edits made on the same Android session do not push back to it.
- Keep the Android app backgrounded but not force-stopped. Android delivers the
  data-only wake cue to `PushFirebaseMessagingService`, which schedules
  `untamo-push-sync`; the snapshot updates and Settings shows the last synced
  time.
- Local alarms still ring from the on-device snapshot without push.
  Force-stopping the app prevents FCM delivery until it is reopened, and
  Doze/battery optimization can delay normal-priority wake cues; allow
  unrestricted battery for the app if timely pushes are needed.

How it works:

- Enabling fetches the FCM token, calls the bridge
  (`POST {endpointBase}/v1/fcm/{appId}/registration`), registers
  `{endpoint, uaid, channelID}` with `backend`, and stores the autopush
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

### Push health and alerting

Owners/admins can query `GET /admin/push-status` with `token` and `adminToken`
headers. The response reports whether push is enabled and integrated, endpoint
and app-id configuration, subscription counts (`subscriptions`,
`webPushSubscriptions`, `autopushSubscriptions`), FCM bridge counts, pending
deliveries, delivery attempts/successes/failures/retries/pruned, configuration
errors, last success/failure timestamps, and the last error message.

Suggested alerting:

- Alert when `enabled` is unexpectedly false or `integratedFcm` changes.
- Alert on any increase in `configErrors` (VAPID/FCM credential or audience
  problems) or when `lastError` becomes non-null.
- Alert on sustained `deliveryFailures` growth or when `lastSuccessAt` stops
  advancing while mutations are occurring.
- Alert when `bridgeUsers`/`bridgeChannels` or subscriptions drop unexpectedly
  (registrations pruned by 404/410 or expired TTLs).
- Keep push best-effort: alarms are scheduled locally on Android and web/desktop
  clients still fall back to foreground/periodic sync, so push lag should not
  page as an alarm outage.

### Always-available baseline sync / offline queue

Independent of opt-in push, `BaselineSyncWorker` runs a unique 15-minute
periodic network-constrained WorkManager job (scheduled on app start/login/
session-valid/boot/package-replaced and canceled on logout/session end). It
calls headless Rust `sync_baseline`, which refreshes `/api/update` and web
colors, merges local offline alarm edits/inserts, flushes them to the server
(keeping pending entries offline on failure), and reschedules `AlarmManager`.
Offline notification Snooze/Stop actions queue an immediate one-time sync
retry; the running egui UI reloads the persisted snapshot when a sync event
arrives. The foreground WebSocket still provides live updates while the app is
open.

## Host bridge (`MainActivity.kt`)

`MainActivity` owns the Activity/JNI entry points and delegates focused
subsystems to helper classes in the same package: `QrScannerController` (CameraX
preview + pure-Rust `rqrr` scanning), `ExportSaver` (SAF export flow),
`PermissionStatus` / `SystemSettingsNavigator` (permission checks and system
settings intents), `AppStateStore` (shared `untamo-egui` paths), and
`NativeLibrary` (single shared `libuntamo_egui.so` loader).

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
- Camera / QR: `requestCameraPermission()` launches the runtime `CAMERA`
  prompt and `nativeOnCameraPermission(granted)` starts the native scanner. The
  Android host overlays a CameraX `PreviewView` on the QR modal preview rect
  (positioned via `setQrPreviewRect`), binds `Preview` + `ImageAnalysis`
  (`KEEP_ONLY_LATEST`, 1280×720) to the Activity lifecycle, and forwards the
  Y-plane luminance buffer directly to the Rust `qr_engine` JNI bridge, which
  applies the crop/zoom and runs `rqrr` decoding with the YUV frame kept alive
  for the synchronous call.
  Pinch zoom uses a native `ScaleGestureDetector`: CameraX
  `CameraControl.setZoomRatio` when hardware zoom is available, otherwise a
  clipped preview-scale fallback. Results cross JNI via `nativeOnQrScanned`,
  `nativeOnQrScanFailed`, `nativeOnQrScanStarted`, and
  `nativeOnQrZoomChanged`; `setQrZoom` drives the `+`/`-`/Reset controls.
- Storage: Rust receives the app's internal files directory via
  `AndroidApp::internal_data_path` and stores state/audio under
  `files/untamo-egui/`.
- Exports: `saveExportFile(filename, mimeType, bytes)` launches Android's
  Storage Access Framework (`ACTION_CREATE_DOCUMENT`), writes the CSV/XLSX
  bytes to the chosen content URI, and reports the result back through
  `nativeOnExportSaveResult`; Rust shows a success/failure toast. Cancel leaves
  nothing written.

## Current status / limits

- Verified on an x86_64 API 35 emulator: install/launch with wgpu Vulkan
  (llvmpipe), login/register UI, soft keyboard text entry and password masking,
  device selection, alarm create/list, Back navigation/backgrounding, runtime
  camera permission, upright CameraX `PreviewView` overlay, native pinch zoom
  and +/- controls, pure-Rust QR decode end-to-end from a virtual-scene QR poster,
  state restore across process restart, Media3 Opus preview/alarm-loop playback with foreground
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
  `backend` FCM credentials or an external autopush-rs stack, which were not
  available in this environment.
- Default server on Android is `http://10.0.2.2:3001` (host loopback from the
  emulator). On physical devices change it in **Server** → **Set Server Address**
  to the LAN address of `backend`; cleartext HTTP is permitted only for
  `localhost`, `127.0.0.1`, and `10.0.2.2`, so other hosts must use HTTPS (or an
  explicit `adb reverse`/tunnel to localhost).
- **Audio:** Android fetches and caches `.opus` tracks and plays them through
  Media3 ExoPlayer in a foreground `mediaPlayback` `Service`
  (`AudioPlaybackService`). The player uses `USAGE_ALARM`, requests audio focus
  (best-effort when starting from an exact-alarm broadcast), holds a local wake
  lock while playing, supports looping/volume, and posts an ongoing playback
  notification with a Stop action. Preview playback and alarm looping are wired
  to the shared `AudioHandle`. A Media3 `MediaSession` exposes system media
  controls/lockscreen metadata via `MediaStyleNotificationHelper`.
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
- **Notifications / lock screen / permissions:** alarm notifications expose
  remote Snooze/Stop actions (UI-attached or headless snapshot sync + server
  PUT + AlarmManager reschedule); the alarm activity requests show-when-locked/
  turn-screen-on only for alarm launches and clears them when the alarm ends.
  Android Settings shows live Notification permission, Full-screen alarms
  (`canUseFullScreenIntent`), and Exact alarms (`canScheduleExactAlarms`)
  statuses with Allow buttons opening system settings; denied full-screen
  intent falls back to the high-priority heads-up notification.
- **Countdown timer reminders:** `ReminderScheduler` mirrors the running
  countdown timers via Rust `nativeComputeNextReminder`/`nativeReminderDue`
  (shared core validation for the current device), schedules a separate exact
  AlarmManager intent, validates due state at fire time, completes the timer
  headlessly (`nativeCompleteTimerReminder`, snapshot save + server PUT with
  offline baseline-sync retry), and posts a `CATEGORY_REMINDER` notification on
  `untamo_notifications` with a Timers deep link. It reschedules on state
  saves, boot/time/timezone/package events, baseline/push syncs, and activity
  lifecycle; foreground Rust timer completion remains authoritative to avoid
  duplicate notifications.
- **Release packaging:** adaptive launcher icon, `version.properties` with
  env/Gradle overrides, R8 minify + resource shrinking with JNI/GameActivity/
  WorkManager keep rules, optional release signing via env, and per-ABI split
  APKs (`arm64-v8a` required release ABI, optional `armeabi-v7a`, `x86_64` for
  emulator) plus AAB output. Verified release x86_64 (signed with debug key)
  installs/launches on the API 35 emulator; arm64-v8a release APK verified
  statically (ELF aarch64, libs, signature, adaptive icon, version metadata).
- **Battery optimization / notification channels:** Settings shows live
  Battery optimization status (`Optimized`/`Unrestricted`) with an Allow
  button that opens the system ignore-battery-optimizations request (fallback
  to the settings list), validates the `untamo_alarms` channel is high
  importance (with an Open button to channel settings when limited), and
  generic app notifications validate the `untamo_notifications` channel
  importance with toast fallback if blocked.
- **Mobile responsive polish:** Device Options wraps long device names with
  dynamic row heights, Admin stacks header actions/ID/Email on narrow screens
  and aligns user controls, and Owner stretches inputs, stacks Server/Port and
  SMTP toggles, uses a responsive Session Length grid with touch-safe value
  boxes on Android, and full-width Apply/Cancel actions.
- **Still planned:** a reference visual comparison pass and real-device
  FCM/Doze verification (see `../docs/EGUI_AND_ANDROID_TODO.md`).
