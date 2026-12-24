# EGUI Parity Ledger

Reference: `old_experiments/front/` (TypeScript + Preact + DaisyUI). Implementation:
`egui`. Update this file whenever user-visible behaviour
intentionally differs from the reference.

## Current progress (2026-12-19)

Implemented in the first slice:

- Desktop crate (`untamo-core` headless in `core/` + `untamo-egui` eframe 0.38 + wgpu in `native-gui/`).
- Inter fonts, DaisyUI light/dark palette approximation, custom styled
  buttons/toggles/checkboxes/radio/sliders/inputs/modals/toasts/dropdowns.
- Session restore/login/logout, registration with `/register-check` WebSocket
  strength check, activation with SHA-512 captcha slice, forgot/reset password,
  resend activation, server address/ping. Login screen positions the form at
  form and action group vertically centered between the navbar and window
  bottom (with compact form styling), centering the action group:
  Forgot Password? left / Reset Password right on one row, stretched resend
  activation button below, then the 48px square QR login button.
- Welcome/time format/device picker, device options table (DaisyUI
  `table table-sm`-style grid: Device / Show / Opt / Edit / Delete columns,
  centered headers/controls, row separators, name + type icon, ghost edit and
  error-coloured ghost delete icon buttons with tooltips), add/edit/delete
  device, show/current selection.
- Alarm list sorted by next trigger, card colours from cardColors, hover/expand
  actions, active toggle, add/edit/delete alarm editor with circular
  ClockWindow time picker (dual hour/minute sliders with each number/spinbox
  group horizontally centered under its slider column, arrows, 12/24h with
  inline AM/PM, wheel on time field) and validated `YYYY-MM-DD` date field; AlarmPop overlay with
  coming-up/edit/reset-snooze/time-left/add-alarm actions; offline alarm
  create/edit/toggle/snooze queueing and server merge/resync toasts.
  Alarm cards match the DaisyUI card metrics: centered 80% content width
  container, `card-body p-2` (8px padding) with 8px child gap, 4px `mb-1`
  spacing, shadow-sm, centered header/column text and baseline time/device/
  occurrence columns (wrapping to additional lines when content is too wide),
  and the hover row (8px gap + `mt-2` + 1px black/10 top
  border + `pt-2`) with 12px semibold labels above `btn-xs` edit/delete and
  `toggle-sm` active controls. Time, device, and weekday/date columns use
  one shared grid (column widths and gaps computed from all visible alarms)
  so all cards line up horizontally across the list; device and weekday/date
  columns are rendered in a fixed-height top-aligned inner row with one shared
  heading row height and vertical offset, so headings and the start of
  descriptions align vertically; descriptions wrap to multiple lines as
  needed and each card grows to fit the tallest description. Minimum column
  widths also keep single device-name words intact while dates may wrap at
  spaces. Every card keeps the same fixed container width
  and wraps long labels/devices/weekdays instead of widening the card. The
  add/edit alarm time digit screen is horizontally centered in its column. Hover hit-testing uses the previous frame's
  complete card rect so the expanded action row stays reachable instead of
  collapsing under the pointer; touch screens tap the card to toggle the same
  row. ClockWindow sliders match `react-circular-slider-svg` (125px SVG, 4px
  track at radius 40.5 with 38.5/42.5 inner/outer radii, value 0 at 6 o'clock
  increasing clockwise, rounded arc caps, `#669900`/`#aaa` hours and
  `#0000ff`/`gray` minutes arcs, white 8px handle with soft drop shadow) and
  persist slider/arrow edits across frames. The time-field wheel uses raw
  wheel events with the reference 20ms debounce, rolling 150ms multiplier
  (3x after 4 previous events, 4x after 5), left-half hours/right-half minutes
  and local-midnight wrap. Hover action rows expand/collapse with a 0.30s
  cubic-in-out height + opacity animation in both directions, and the header
  countdown fades on the same timeline. The circular Add Alarm FAB has layered
  colored-glow + ambient/key shadows that deepen smoothly on hover and compress
  when pressed. Its `+` is a bold white round-capped glyph with a small
  drop shadow (matching the reference `text-white text-2xl font-bold` span).
- Alarm execution: local watcher scheduling, PlayAlarm screen with analog-clock
  snooze press-hold, turn-off toggle, Close Task math modal (solve or
  press-hold Brain Freeze snooze), 5-minute auto-snooze, audio cache/playback
  (rodio + backend WAV resources), tune preview/refresh in the alarm editor.
- Every text field (`widgets::text_input` / `text_area`) has an accessible
  editing context menu with Undo, Redo, Cut, Copy, Paste and Select All:
  right-click, touch long-press, Menu key or Shift+F10 opens it at the caret
  or pointer; arrow keys move focus across enabled items, Enter/Space
  activates, Escape/click-outside closes. Selection is preserved across
  right-click/menu clicks, password fields disable Cut/Copy, shortcut hints
  are shown (Ctrl/Cmd labels), and clipboard access uses the OS clipboard
  (`arboard` desktop, Android `ClipboardManager` via JNI). Standard keyboard
  shortcuts (Ctrl/Cmd+A/C/X/V/Z/Shift+Z/Y, word deletion, Home/End, shifted
  selection/navigation) remain active through the egui TextEdit.
- Shared button metrics now follow DaisyUI 5 (`btn-xs` 24px/11px,
  `btn-sm` 32px/12px, default 40px/14px, `btn-lg` 48px/18px, semibold 600
  with 1px border-box width); modal boxes use DaisyUI widths/padding
  on desktop (512/384/320 content + 24px padding) and circular 32px close
  buttons fixed in a non-scrolling top-right header for every dismissible
  modal (confirmation dialogs included), with modal action buttons using
  default 40px sizes. On narrow/Android screens modals use 16px outer margins
  and 16px card padding, center within system-bar/IME-safe insets, and stack
  wide settings rows/color columns to avoid overflow; radio groups distribute
  options across equal-width columns and sliders stretch to the row width with
  right-aligned value labels.
  Disabled buttons, icon buttons and disabled delete actions use dedicated
  theme-aware palette tokens (neutral disabled fill, border and text; light
  #e2e8f0/#475569 and dark #2b3440/#aab7c5) instead of translucent variant
  colours, guaranteeing >= 4.5:1 text contrast in both themes.
- Settings modal (theme, toolbar position, panel size, alarm colors, time
  format, snooze press, volume, close task, notification, clear settings),
  alarm-color editor matching the reference `HexColorPicker` (200×200
  saturation/value square with rounded corners + 24px hue strip, circular
  colour-filled pointers, live updates), side-by-side 192px target buttons
  with primary selection ring, Default, Save Theme form and Load Theme
  dropdown; saved color schemes synced via `/api/web-colors`; desktop OS
  notifications via `notify-rust` honoring Desktop/Toast/Both/None with toast
  fallback when notifications are unavailable (Android uses the same routing
  with platform-specific "System" wording and a native app-notification
  channel); settings +/- density levels
  and viewport/mobile max-size clamping; Admin Info popover with End Admin
  Session; logo/hover/click animation, PlayAlarm label/clock animation,
  reduced-motion opt-out via `UNTAMO_REDUCED_MOTION=1`, and colored emoji via
  the system Noto/Apple/Segoe color emoji font when available. Fixed navbar
  matches the reference radial blue gradient (smooth vertex-colour mesh),
  natural-aspect clock logo at `height * 0.9`, brand/logo spacing, 12px bold
  underlined nav links with 34px hit boxes, 4px gap, trailing Lucide Play /
  Chevron indicators, and contextual LogIn/Register ordering.
- Desktop window/taskbar icon uses the bundled Untamo logo, with a system-tray
  icon and `Show/Hide` + `Quit` menu matching the Tauri reference (Linux
  `ksni`/StatusNotifierItem, tray icon renders the same 32px logo with ARGB32
  pixmap and tooltip; Windows/macOS use `tray-icon`, double-click shows/focuses,
  menu on right-click). The Linux build targets native Wayland only (eframe's
  X11 backend is disabled). Closing the window or choosing `Show/Hide` destroys
  the Wayland toplevel so it leaves the taskbar and alt-tab list completely;
  the process keeps background logic/alarms/tray alive in a hidden loop and
  recreates a fresh window on tray Show/double-click or alarm activation.
  On Windows/macOS, closing/minimizing hides the window (`Visible(false)`) and
  tray actions restore/unminimize/focus it. Background events/alarm ticking run
  in `App::logic` while visible and in the hidden loop without a window. On
  Wayland the window-frame/taskbar icon is set directly on the `xdg_toplevel`
  through `xdg_toplevel_icon_v1` (icon name `untamo` plus 32px/128px SHM pixel
  buffers), with `untamo.desktop` + hicolor `untamo.png` under `$XDG_DATA_HOME`
  written as fallback when missing; Windows/macOS keep direct window icons.
- User menu, edit profile, about modal, admin login/users/confirm flow, owner
  settings form aligned to backend `OwnerSettings` (Turso local/remote).
- Action WebSocket loop (connect, wsPair handshake, heartbeat, broadcast
  handling, reconnect).
- QR pairing dialog (generated 228x228 QR, 15s refresh) and QR login modal
  with live cross-platform camera preview and scanning (`camera-rs` native
  capture + `rqrr` decoder in a shared Rust worker, egui texture preview),
  stop/cancel releasing the camera, JSON `{token, server}` parsing and manual
  payload fallback; emoji picker shown as an anchored floating panel directly
  below the active message/device-name input (aligned to the field's left
  edge, toggled from the emoji button, scroll height clamped to the viewport,
  closing on X/Escape or parent close). Emoji data from
  `/assets/emoji-data.json` is compiled at build time into sorted static
  structs/category index tables embedded in the desktop and Android binaries
  (no runtime download/JSON parse; the picker opens immediately). The emoji
  grid is virtualized with fixed-height rows via `ScrollArea::show_rows`, so
  only visible rows shape/rasterize color glyphs, and cached search/category
  results avoid rescanning the table each frame. Text queries are filtered by
  a dedicated background worker thread with a 70ms debounce and request-id
  stale-result rejection; egui rendering/texture work stays on the main thread.
  The first visible default-category page (72 glyphs) is prewarmed one glyph
  per idle frame into egui's font atlas so the first picker open does not pay a
  single-frame color-glyph rasterization spike.

- Android host bring-up: Gradle/Kotlin GameActivity project (`android/`),
  Rust `android_main` with wgpu/Vulkan, edge-to-edge insets, IME text/selection
  bridge, runtime CAMERA permission + shared `camera-rs` Camera2 scanner, Back
  handling, internal files-dir state storage, and emulator default server
  (`10.0.2.2:3001`). Verified login, IME entry, device selection, alarm create,
  camera preview, Back navigation, and state restore on API 35 x86_64.
- Android M5 core: Media3 ExoPlayer foreground playback of cached Opus with
  playback notification/stop action, Rust-computed exact AlarmManager
  scheduling + boot/time/package reschedule receivers, background alarm firing
  from a killed process with foreground alarm audio + high-priority/full-screen
  notification, and alarm deep-link routing into PlayAlarm.
- Android M6 opt-in push sync: Settings Background sync section (Off/Enabling/
  On/Error/Unavailable + enable/disable/retry/last synced), backend push
  config/subscription client in `untamo-core`, FCM bridge registration/token
  update/keepalive/unregister via JNI + Android Keystore storage, WorkManager
  keepalive/token/cleanup/sync workers, bodyless `chid`-validated FCM service,
  headless `nativeSyncFromPush` snapshot sync (update + web colors + 401
  clearing) with running-UI refresh signalling, and AlarmManager rescheduling.
  Verified emulator fallback states; real Firebase/autopush-rs smoke pending.
- TypeScript reference screenshot baseline under `native-gui/tests/reference/`
  (`capture.mjs`, 13 PNGs, `manifest.json`, `README.md`) captured from the
  live `old_experiments/front/` against a seeded temporary `backend` server with
  animations disabled. Known reference differences are documented there
  (updated native logo, native responsive narrow modals/forms, Android-only
  settings rows, HTML/CSS vs egui painting). A comparison pass aligned alarm
  card width/centering and the Log Out error-outline button with the reference.
  Current Leptos web captures (13 PNGs + manifest) live in
  `native-gui/tests/reference/leptos/` and are generated by the same
  dependency-free CDP capture script against the backend-served web build.
- `egui_kittest` wgpu snapshot harness: shared `UntamoApp::draw` plus a
  test-only constructor drives the real app under golden snapshots. 27
  snapshots cover login, register, activate, reset password, alarm list,
  settings, device options, alarm editor (including dark mobile), welcome,
  play alarm, user menu, profile, alarm colors, about, QR login/pairing, add
  device, delete alarm, timers, timer picker/finished popup, and stopwatch
  across light/dark and desktop/mobile widths; admin/owner narrow layouts have
  accessibility/semantic assertions. Harnesses run with egui_kittest's
  accessible-name check enabled; custom widgets and text inputs expose
  AccessKit labels/roles, with tests for tab order/wrap, Escape modal close,
  checkbox/button activation, slider arrow keys, WCAG AA text/input/form/
  disabled token contrast, and 2x DPI/1.5x zoom layouts. Goldens live under
  `native-gui/tests/snapshots` and are refreshed with
  `UPDATE_SNAPSHOTS=1 cargo test -p untamo-egui --lib kittest_tests`. Harness
  runs are serialized to avoid concurrent llvmpipe context crashes.
- Desktop background reliability: Linux XDG autostart launches
  `untamo --background` hidden in the tray at login (isolated dev sessions and
  `UNTAMO_DISABLE_AUTOSTART=1` skip installation); explicit Quit hands off to a
  detached `untamo --scheduler` process that syncs periodically and relaunches
  the app with `--ring <alarm-id>` on due alarms or normally for finished
  timers, with file locks for GUI handoff and duplicate prevention; persisted
  alarms ring even when the server is unreachable; suspend/resume forward jumps
  keep the pending due so elapsed alarms ring on wake; backwards clock jumps and
  timezone/DST changes reschedule; hidden/background mode retries session
  validation and refreshes snapshots periodically. Linux desktop packaging is
  available via `native-gui/package-linux.sh`.
- Android UX polish: haptic feedback on snooze/task-solve/turn-off, IME
  Done/dismiss surrenders field focus, focused text fields scroll into view when
  the IME opens, and `onPause` refreshes the alarm plan/baseline sync.
- Android battery-optimization education and notification channel validation:
  Settings shows live Battery optimization status (`Optimized`/`Unrestricted`)
  with an Allow button opening the system ignore-battery-optimizations request
  (fallback to settings list), and validates the `untamo_alarms` channel is
  still high importance (`Limited` + Open channel settings otherwise); generic
  app notifications validate the `untamo_notifications` channel importance and
  fall back to toast when blocked.
- Android mobile responsive polish: Device Options rows wrap long device
  names with dynamic heights and compact narrow columns; Admin page stacks
  top buttons/ID/Email and aligns Active/Admin/Delete columns; Owner page
  stretches fields, stacks Server/Port and SMTP toggles, uses a responsive
  Session Length grid with touch-safe value boxes on Android (avoiding
  DragValue changes while scrolling) and full-width Apply/Cancel actions.
- Android release packaging: adaptive launcher icon, versioned builds
  (`version.properties` + env/Gradle overrides), R8 minify/resource shrinking
  with JNI/GameActivity/WorkManager/Room keep rules, optional env-configured
  release signing, per-ABI split APKs (`arm64-v8a` release default, `x86_64`
  emulator, optional `armeabi-v7a`) and AAB output via a reproducible
  `--locked` `android/build.sh`. Verified signed release x86_64 install/launch
  on API 35 and arm64-v8a APK contents/signature statically.

- Native CBOR wire transport: `backend` content-negotiates
  `application/cbor` on every REST endpoint (JSON APIs, `/v1/fcm/*`, error/404
  bodies, CBOR byte strings for captcha/audio, CBOR `null` for `/ping`) and on
  WebSockets via the `untamo.cbor` subprotocol (`WsHub` stores per-connection
  format and broadcasts JSON text or CBOR binary envelopes; `/register-check`
  supports both), while JSON remains the default for the untouched `old_experiments/front/`
  web client and existing callers. `untamo-core` prefers CBOR HTTP/WS, decodes
  by response content type, retries legacy servers as JSON with a per-base
  cache, and prefers CBOR for the native `/v1/fcm/*` push bridge with automatic
  JSON fallback for external autopush-rs (Google FCM HTTP v1/OAuth stay JSON).
  Verified with `backend` CBOR tests, `untamo-core` mock/live-server tests,
  desktop debug/release builds, and API 35 x86_64 emulator login/update/web
  colors/Opus audio download/`/action` WebSocket traffic. Known framework
  limitation: Laravel emits method-mismatch 405 HTML before route middleware, so
  that page is not transcoded even with `Accept: application/cbor`; all REST
  handler/error responses are.
Still planned (see `EGUI_AND_ANDROID_TODO.md` and
`CROSS_PLATFORM_TODO.md`): desktop/reference visual comparison review using the
captured TS reference baseline, real-device FCM/Play services smoke and Doze
latency verification, and Android baseline WorkManager emulator
re-verification.

## Deliberate/known divergences

- **Custom egui widgets:** DaisyUI components are approximated with custom
  painted widgets instead of CSS; exact spacing/typography will be tightened
  against captured reference screenshots in M0/M1. Weekday selectors in the
  alarm editor are spread across equal-width columns like radio groups, and
  dark-mode inputs/auth forms use dedicated darker field backgrounds with light
  text and high-contrast form labels (improving on the reference CSS dark form
  text contrast).
- **Alarm card hover actions:** the reference shows/hides the Edit/Active/
  Delete row instantly on mouse enter/leave; our row animates open and closed
  over 0.30s (height clip + fade, cubic-in-out both ways) and fades the timing
  countdown with it. Hit-testing keeps the full expanded rect during the
  transition so the controls remain reachable and reversing mid-animation is
  smooth.
- **Icons:** Lucide/inline SVGs from the React frontend are bundled and
  rasterized/tinted for egui; button icon sizing follows egui layout rather
  than HTML SVG flow.
- **Logo:** the native app uses the updated `kello.svg` logo for the navbar
  and generated app/tray/launcher icons; the reference `old_experiments/front/` still renders
  the older alarm-clock artwork.
- **Device icons:** now use the imported Lucide SVGs via the shared icon helper.
- **QR login camera:** live scanning uses the shared Rust `camera-rs` + `rqrr`
  worker and an egui preview texture instead of the browser `qr-scanner`
  library; manual token/JSON entry remains as a debug-only camera-less
  fallback. Desktop webcam scanning and Android runtime CAMERA permission +
  Camera2 preview are
  verified. Android prefers the back-facing camera with a default-selector
  fallback, bounds open/session/first-frame waits with timeouts and logs, and
  accepts YUV_420_888 chroma plane lengths that end at the last sample byte
  (fixing real-device previews stuck on "Starting camera…").
- **Emoji picker placement:** the reference embeds emoji-mart inline below the
  input and lets the modal grow; our picker is an anchored floating panel below
  the field so the parent modal keeps its size. Data/categories/search/append
  behavior remains the same.
- **Emoji rendering:** picker and data match the reference pipeline. Desktop
  loads a system color-emoji font (Noto Color Emoji / Apple Color Emoji / Segoe
  UI Emoji at runtime) into the egui font stack so native emoji render in
  color when present; Android loads `/system/fonts/NotoColorEmoji.ttf` (or
  product/regular variants) ahead of the bundled DejaVu fallback so color emoji
  render correctly instead of DejaVu's monochrome outlines (verified on API 35
  x86_64 emulator).
- **Alarm editor time/date:** implemented the dual circular ClockWindow time
  picker and validated `YYYY-MM-DD` date field; the native browser date-picker
  calendar popup is not replicated (text entry plus validation only). egui
  wheel events have no per-event timestamps, so multiple wheel events delivered
  in one frame are spread at the reference's 20ms minimum spacing ending at
  the frame time; the rounding guards in the reference slider callbacks are
  not reproduced (handle positions map linearly to the full 24h/60m range).
- **New alarm default weekday:** reference `onAddOpen` computes an invalid
  `getDay()-1` bit shift for Sunday; our draft uses Monday-based weekday bits
  consistently (today's weekday selected).
- **Non-2xx handling:** registration/password reset now report HTTP failures
  instead of the TS `fetch` quirk that could show success on non-2xx.
- **Owner screen:** backend uses Turso/libSQL in local (`sqlite:`/`file:`) or
  networked (`libsql://`) mode and exposes `databaseType`, sanitized
  `databasePath`, and `databaseAuthConfigured` (never the token). The Mongo-era
  URI/user/password fields were removed; UI shows read-only Turso configuration
  plus the editable Owner ID, SMTP, and session fields supported by
  `OwnerSettings`.
- **Desktop tray & window backend:** the Tauri reference uses a tray icon
  (`Show/Hide`, `Quit`, double-click show/focus) and prevents exit on window
  close. Our desktop app adds the taskbar/window icon and equivalent tray
  actions, removes the window from the taskbar when hidden, and restores/focuses
  it on tray Show or alarm activation. The Linux build targets Wayland only
  (eframe's X11 backend is not enabled and there is no X11 event-loop forcing).
  Because eframe/winit 0.30 cannot hide/unmap or unminimize an xdg-shell
  toplevel in place, Wayland hide closes/destroys the window while keeping the
  app (runtime, audio, alarms, tray) alive in a windowless loop around
  `eframe::run_native`, and Show/alarm reopens a fresh window with the same
  app state. Wayland taskbar icons rely on app_id `untamo` matching
  `$XDG_DATA_HOME/applications/untamo.desktop` and hicolor `untamo.png` icons
  installed at startup when missing. In addition, the Wayland window-frame and
  taskbar icon is applied directly to the `xdg_toplevel` via
  `xdg_toplevel_icon_v1` (icon name `untamo` and 32/128px ARGB8888 SHM
  buffers), using winit's `WindowExtWayland::xdg_toplevel` plus a foreign
  display connection to the existing Wayland socket; Windows/macOS keep direct
  window icons.
- **Notifications:** desktop routes Desktop/Both to native OS notifications
  via `notify-rust` (no HTTPS requirement unlike the browser), falls back to an
  in-app toast if the OS notification fails, and keeps Toast-only as toast.
  Android presents the same persisted option as "System" instead of "Desktop",
  posts generic alerts to the high-importance `untamo_notifications` channel
  through `AppNotifications`/JNI, falls back to an in-app toast when
  notifications are blocked/unavailable, and asks for POST_NOTIFICATIONS when
  the user opts into System/Both (alarm firing keeps its separate
  `untamo_alarms` channel). Running countdown timers are scheduled as dedicated
  non-alarm reminders (`ReminderScheduler`/`ReminderReceiver`) on a separate
  exact AlarmManager intent; due timers are validated and completed headlessly,
  posted as `CATEGORY_REMINDER` notifications on `untamo_notifications`, and
  tapping them deep-links to the Timers route after session restore.
- **Audio format:** desktop downloads cached `.wav` tracks (rodio WAV only);
  Android matches the frontend `.opus` path and plays cached Ogg Opus through
  Media3 ExoPlayer in a foreground `mediaPlayback` service using
  `USAGE_ALARM`, wake lock, looping/volume, audio focus, and a playback
  notification (Stop for previews, Snooze/Stop for alarm playback). Preview/
  ringing live in the same service.
- **Android exact alarms:** a Kotlin `AlarmScheduler` mirrors the foreground
  watcher via a Rust `nativeComputeNextAlarm` helper, schedules
  `setExactAndAllowWhileIdle`, reschedules on state saves/time/boot events, and
  fires cached alarm audio + a high-priority/full-screen notification even when
  the app process was killed. Notification/deep-link launch routes directly to
  PlayAlarm. Both alarm notifications expose remote Snooze/Stop actions: with
  the egui UI attached the action goes through the normal in-app snooze/turn-off
  path (state + server update + reschedule); from a killed process the action
  is applied headlessly to the persisted snapshot and PUT to the server (marked
  offline on failure) before rescheduling, with a short dismissal guard so a
  stale launch intent cannot re-ring a dismissed alarm. The alarm activity
  requests show-when-locked/turn-screen-on only for alarm launches and clears
  them when the alarm ends; Android 14+ full-screen-intent availability is
  checked via `canUseFullScreenIntent()` and surfaced in Android Settings with
  Notification permission / Exact alarms statuses and system-settings links
  (denied full-screen falls back to the high-priority heads-up notification).
  Battery optimization status/onboarding and `untamo_alarms` channel
  high-importance validation are surfaced in the same section, and generic app
  alerts validate the `untamo_notifications` channel importance with toast
  fallback when blocked.
  Baseline background sync runs an always-available 15-minute WorkManager
  periodic job (plus on-demand retries) that calls headless Rust
  `sync_baseline`: refreshes `/api/update` + web colors, preserves and flushes
  queued offline alarm edits/inserts, reschedules `AlarmManager`, and notifies
  a running UI to reload the snapshot. Session end cancels the periodic job and
  login/session-valid/boot reschedules it; battery-optimization education
  remains pending.
- **Android host:** uses GameActivity + a small Kotlin/JNI bridge for insets,
  IME text state, Back, and camera permission; standard system bars remain
  visible (edge-to-edge with content inset), and modals clamp to the phone
  width inside 16px safe-area-aware margins. `winit 0.30.13` lacks GameActivity IME text events, so text is synced
  through the host bridge instead of winit.
- **Push sync:** opt-in Android-only "Background sync" section in Settings
  (hidden desktop). Uses `backend` `/api/push/config` +
  `/api/push/subscription` and an autopush-compatible FCM bridge; `backend`
  now integrates that bridge directly when `AUTOPUSH_FCM_CREDENTIALS` is set
  (`/v1/fcm/{appId}/registration` + FCM HTTP v1 sender), while empty
  credentials preserve external autopush-rs bodyless VAPID delivery. Wake cues
  are bodyless/no payload data and never alarm triggers; bridge secrets are
  stored encrypted with Android Keystore; WorkManager handles token refresh,
  24h keepalive, cleanup, and headless snapshot sync; local AlarmManager
  remains authoritative. Fallback (off/server disabled/no Play services/FCM
  error) leaves alarms and UI unchanged. `android/app/google-services.json` is
  gitignored (with a tracked `.example` placeholder for local builds); real Firebase credentials and
  either integrated FCM service-account credentials or an external autopush
  deployment are required for live delivery.
