# EGUI Parity Ledger

Reference: `front/` (TypeScript + Preact + DaisyUI). Implementation:
`egui/crates/untamo-egui`. Update this file whenever user-visible behaviour
intentionally differs from the reference.

## Current progress (2026-12-19)

Implemented in the first slice:

- Desktop workspace (`untamo-core` headless + `untamo-egui` eframe 0.38 + wgpu).
- Inter fonts, DaisyUI light/dark palette approximation, custom styled
  buttons/toggles/checkboxes/radio/sliders/inputs/modals/toasts/dropdowns.
- Session restore/login/logout, registration with `/register-check` WebSocket
  strength check, activation with SHA-512 captcha slice, forgot/reset password,
  resend activation, server address/ping. Login screen positions the form at
  form and action group vertically centered between the navbar and window
  bottom (with compact form styling), centering the action group:
  Forgot Password? left / Reset Password right on one row, stretched resend
  activation button below, then the 48px square QR login button.
- Welcome/time format/device picker, device options table, add/edit/delete
  device, show/current selection.
- Alarm list sorted by next trigger, card colours from cardColors, hover/expand
  actions, active toggle, add/edit/delete alarm editor with circular
  ClockWindow time picker (dual hour/minute sliders, arrows, 12/24h, wheel on
  time field) and validated `YYYY-MM-DD` date field; AlarmPop overlay with
  coming-up/edit/reset-snooze/time-left/add-alarm actions; offline alarm
  create/edit/toggle/snooze queueing and server merge/resync toasts.
  Alarm cards match the DaisyUI card metrics: centered container
  `mx-auto w-full max-w-[80%] px-4`, `card-body p-2` (8px padding) with 8px
  child gap, 4px `mb-1` spacing, shadow-sm, centered baseline time/device/
  occurrence columns, and the hover row (8px gap + `mt-2` + 1px black/10 top
  border + `pt-2`) with 12px semibold labels above `btn-xs` edit/delete and
  `toggle-sm` active controls. Hover hit-testing uses the previous frame's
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
  when pressed.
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
  (512/384/320 content + 24px padding, 432/560/368px outer) and circular
  32px close buttons, with modal action buttons using default 40px sizes.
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
  fallback when notifications are unavailable; settings +/- density levels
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
  settings form aligned to back_rust `OwnerSettings` (SQLite only).
- Action WebSocket loop (connect, wsPair handshake, heartbeat, broadcast
  handling, reconnect).
- QR pairing dialog (generated 228x228 QR, 15s refresh) and QR login modal
  with live cross-platform camera preview and scanning (`camera-rs` native
  capture + `rqrr` decoder in a shared Rust worker, egui texture preview),
  stop/cancel releasing the camera, JSON `{token, server}` parsing and manual
  payload fallback; emoji picker from `/assets/emoji-data.json`.

- Android host bring-up: Gradle/Kotlin GameActivity project (`egui/android/`),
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

Still planned (see `EGUI_AND_ANDROID_TODO.md`): desktop visual baseline/golden
review and colored emoji font, baseline WorkManager periodic sync/offline
queue, Android notification type mapping/reminder channels and notification
actions, lock-screen full-screen-intent validation/permission onboarding
polish, release/ABI packaging, real-device FCM/Play services smoke and
Doze verification, kittest goldens.

## Deliberate/known divergences

- **Custom egui widgets:** DaisyUI components are approximated with custom
  painted widgets instead of CSS; exact spacing/typography will be tightened
  against captured reference screenshots in M0/M1.
- **Alarm card hover actions:** the reference shows/hides the Edit/Active/
  Delete row instantly on mouse enter/leave; our row animates open and closed
  over 0.30s (height clip + fade, cubic-in-out both ways) and fades the timing
  countdown with it. Hit-testing keeps the full expanded rect during the
  transition so the controls remain reachable and reversing mid-animation is
  smooth.
- **Icons:** Lucide/inline SVGs from the React frontend are bundled and
  rasterized/tinted for egui; button icon sizing follows egui layout rather
  than HTML SVG flow.
- **Device icons:** now use the imported Lucide SVGs via the shared icon helper.
- **QR login camera:** live scanning uses the shared Rust `camera-rs` + `rqrr`
  worker and an egui preview texture instead of the browser `qr-scanner`
  library; manual token/JSON entry remains as a camera-less fallback. Desktop
  webcam scanning and Android runtime CAMERA permission + Camera2 preview are
  verified.
- **Emoji rendering:** picker and data match the reference pipeline. Desktop
  loads a system color-emoji font (Noto Color Emoji / Apple Color Emoji / Segoe
  UI Emoji at runtime) into the egui font stack so native emoji render in
  color when present; Android still relies on its bundled system fallback
  (not yet verified as color-rendered on-device).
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
- **Owner screen:** back_rust is SQLite-only and does not expose Mongo
  `databaseType`; UI shows `Database Type: SQLite` and only exposes fields
  supported by `OwnerSettings`.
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
  Android generic alert notifications still use in-app toasts; alarm firing
  uses the native high-priority notification channel.
- **Audio format:** desktop downloads cached `.wav` tracks (rodio WAV only);
  Android matches the frontend `.opus` path and plays cached Ogg Opus through
  Media3 ExoPlayer in a foreground `mediaPlayback` service using
  `USAGE_ALARM`, wake lock, looping/volume, audio focus, and a playback
  notification with Stop. Preview/ringing live in the same service.
- **Android exact alarms:** a Kotlin `AlarmScheduler` mirrors the foreground
  watcher via a Rust `nativeComputeNextAlarm` helper, schedules
  `setExactAndAllowWhileIdle`, reschedules on state saves/time/boot events, and
  fires cached alarm audio + a high-priority/full-screen notification even when
  the app process was killed. Notification/deep-link launch routes directly to
  PlayAlarm. Lock-screen full-screen-intent verification, WorkManager refresh,
  notification type mapping, and remote Snooze/Stop notification actions remain
  pending.
- **Android host:** uses GameActivity + a small Kotlin/JNI bridge for insets,
  IME text state, Back, and camera permission; standard system bars remain
  visible (edge-to-edge with content inset), and modals clamp to the phone
  width. `winit 0.30.13` lacks GameActivity IME text events, so text is synced
  through the host bridge instead of winit.
- **Push sync:** opt-in Android-only "Background sync" section in Settings
  (hidden desktop). Uses `back_rust` `/api/push/config` +
  `/api/push/subscription` and an autopush-compatible FCM bridge; `back_rust`
  now integrates that bridge directly when `AUTOPUSH_FCM_CREDENTIALS` is set
  (`/v1/fcm/{appId}/registration` + FCM HTTP v1 sender), while empty
  credentials preserve external autopush-rs bodyless VAPID delivery. Wake cues
  are bodyless/no payload data and never alarm triggers; bridge secrets are
  stored encrypted with Android Keystore; WorkManager handles token refresh,
  24h keepalive, cleanup, and headless snapshot sync; local AlarmManager
  remains authoritative. Fallback (off/server disabled/no Play services/FCM
  error) leaves alarms and UI unchanged. The checked-in `google-services.json`
  is a placeholder for buildability/setup docs; real Firebase credentials and
  either integrated FCM service-account credentials or an external autopush
  deployment are required for live delivery.
