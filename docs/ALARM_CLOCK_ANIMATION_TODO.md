# Cartoon Alarm Clock Animation — TODO (egui + web)

Status: **In progress — first implementation landed** (egui rig + web inline SVG/CSS; see progress notes below; remaining polish items stay unchecked below)  
Goal: make the alarm clock SVG feel cartoonishly alive — snapping bells,
bouncing body, spinning hands — on both `native-gui` (egui) and `web`
(Leptos), using **transform-only animation** over cached part sprites and
leaving idle CPU and retained memory essentially unchanged.

- `native-gui/src/clock_preview.rs` (`--clock-test` animation-only egui app)
- `web/clock-test.html` (standalone browser animation test page)

## Test apps (animation-only)

- **egui**: run `cargo run -- --clock-test` from `native-gui/` (or
  `untamo --clock-test` from the packaged binary). The window shows only the
  animated clock: `[Idle]` / `[Ring]` / `[Hello]` buttons and keys `1`/`2`/`3`
  switch modes, clicking the clock replays the 2 s `Hello` one-shot (then it
  returns to `Idle`), and `UNTAMO_REDUCED_MOTION=1` shows the rest pose.
  `Set Time…` (or key `T`) opens the shared **Set Time** modal (same circular
  hour/minute sliders and spin controls as the alarm editor) to set the
  clock's rest pose for Idle/Hello. Ring instead picks a new random wrong
  starting time at least 25 minutes (minute hand) and 3 hours (hour hand)
  away from the live time, then runs the 15 s hesitant settle.
- **web**: from the repository root run
  `python3 -m http.server 8000` and open
  `http://127.0.0.1:8000/web/clock-test.html`. The page fetches the canonical
  clock SVG, prefixes its IDs and wraps the animated parts in the browser,
  loads `web/assets/extra.css`, and displays only the animation with
  Idle/Ring/Hello controls, click-to-replay Hello, a size slider, a `07:30
  hands` toggle for the static Idle pose, and a reduced-motion status note.
  Ring ignores the toggle and starts from a random far-away time. (Opening the
  file directly via `file://` cannot fetch the SVG; the page prints the
  server command.)

## Progress (implemented)

- [x] Shared analytic pose spec (`Ring` 0.9 s loop, `Hello` 2 s one-shot,
      `Idle` rest) with pivots from the SVG part table: `native-gui/src/ui/alarm_clock.rs`
      and matching sampled CSS keyframes in `web/assets/extra.css`.
- [x] **egui**: per-part textures rasterized once per slot/scale, tight-cropped
      and cached in egui temp data (`Header` + `Ringing` slots only, clamped to
      ≤ 1024 px tall); static artwork packed into one body texture, with
      separate animated layers for the `bell_holder` arc and the two bell
      mounting stubs; drawn as transform-only
      textured quads. Header logo now runs `Hello`; PlayAlarm uses the SVG
      rig in `Ring` mode with a per-ring random starting time.
- [x] **web**: `web/build.rs` generates prefixed inline SVG variants from the
      canonical `native-gui/assets/icons/alarm-clock.svg` (unique IDs per
      slot, animated parts wrapped in `<g class="clock-*">`); new
      `web/src/clock.rs` `AnimatedClock` component replaces the animated `<img>`
      in the header and PlayAlarm snooze button. Animations are CSS keyframes
      on `transform` with `prefers-reduced-motion` disabling them; no JS loop.
      PlayAlarm passes the alarm time via `--clock-hour-base` / `--clock-minute-base`
      so the hands start at the alarm time even under reduced motion.
- [x] Removed the duplicate `native-gui/assets/icons/logo.svg` (unused) and
      `web/assets/logo.svg`; `web/build.sh` now derives `dist/logo.svg` from the
      canonical alarm-clock SVG, and `backend/public/logo.svg` stays the
      generated static fallback for favicon/PWA use.
- [x] Texture accounting: `ClockRig` tracks `pixel_bytes`, logs it with
      `tracing::debug!`, debug-asserts a 4 MB worst-case budget at the 1024 px
      clamp, and a unit test checks tight cropping / bounded size.
- [x] Alarm popup hands: when Ring starts, the clock picks random starting
      hand angles (`random_ring_start` in
      `core/src/domain/clock_animation.rs`; native OS RNG, web `Math.random`,
      mirrored in `web/clock-test.html`). The minute hand is offset by 25-30
      minutes and the hour hand by 1.8-4 hours, either direction, from the
      live hand angles. From that start (elapsed 0), PlayAlarm runs the shared
      hesitant choreography: false start, eager dash, backtrack/hesitation,
      commit past the target, then a decaying oscillation that settles
      exactly on the live wall-clock time at 15 s. Both hands use
      absolute-degree offsets so the overshoot remains visible; afterwards
      they track the current time continuously on both egui and web. Web
      `AnimatedClock`
      updates the CSS base hand variables at ~30 fps during the 15 s settle
      (then once per second; only when the string changes); Ring CSS no longer
      spins the minute hand or wobbles the hour hand. Web `PlayAlarmPage`
      memoizes `ringing_alarm` so the 1 s `data.now` tick does not recreate
      the clock component and reset its seek timer.
- [x] Android live launcher clock icon via the AOSP Launcher3 dynamic clock
      standard (`com.android.launcher3.LEVEL_PER_TICK_ICON_ROUND` +
      `HOUR_LAYER_INDEX`/`MINUTE_LAYER_INDEX`/`SECOND_LAYER_INDEX`/
      `DEFAULT_*` metadata). `mipmap-anydpi-v26/launcher_clock.xml` is an
      adaptive icon whose foreground `LayerDrawable` holds the static dial,
      hour and minute hand layers (rotating by launcher level to the current
      time; authored at 12:00 with default 0/0/0 and calibrated pivot/angle),
      and static nub. Per-density layer PNGs are generated from the canonical
      alarm-clock SVG; unsupported launchers fall back to the existing static
      `@mipmap/ic_launcher` icon.
- [x] Toolbar logo hands now show the local wall-clock time on egui and web:
      egui passes `Local::now()` hour/minute to the rig and schedules a
      repaint at the next minute boundary (snapshots pin 12:00 under test);
      web `AnimatedClock` with `live_time` updates `--clock-hour-base` /
      `--clock-minute-base` from `Date` (~1 s timer, DOM base variables only
      change on a minute tick), including during reduced motion.
- [x] Verification so far: native `cargo test --lib` (113 passed, snapshots
      updated for new logo/PlayAlarm rendering); web release build
      (`PROFILE=release ./web/build.sh`, `backend/public` synced); existing
      `web/e2e-smoke.mjs` passed against a temp server; CDP check confirmed
      inline clock idle/active modes, animation names, reduced-motion, and
      that the toolbar clock's base hand variables match the browser's local
      wall-clock time; standalone Chromium checks covered ring/hello poses and
      alarm-time hands.
- [x] Toolbar/snapshot determinism: unit/snapshot tests pin the toolbar clock
      to 12:00 (`toolbar_clock_time` under `cfg(test)`), while production
      schedules a repaint at the next minute boundary and updates the hands.
      Real-time edits inside an active `Hello` one-shot still return to the
      current local time because both modes derive from the same base angle.

Related files:
- `native-gui/assets/icons/alarm-clock.svg` (canonical detailed clock; web
  build script and `dist/logo.svg` derive from it)
- `web/assets/logo.svg` / `native-gui/assets/icons/logo.svg` (removed duplicates;
  `backend/public/logo.svg` remains the generated static fallback)
- `native-gui/src/app.rs` (header logo, whole-image rotate/scale shake)
- `native-gui/src/ui/play_alarm.rs` (procedural ringing clock, no SVG yet)
- `web/src/lib.rs` (header logo `<img>` + `.LogoClock`)
- `web/src/pages.rs` (PlayAlarm snooze button `<img>` + `.AlarmClock`)
- `web/assets/extra.css` (hand-maintained CSS; copied by `web/build.sh`)
- `web/assets/style.css` (generated/prebuilt; do not hand-edit)

## Current state

- The detailed clock SVG is ~30 KB Inkscape output, `viewBox="0 0 222.62 303.61"`,
  with **no visible text labels** but semantic `id`s on its parts (see table).
  Five identical copies exist across `native-gui/assets/icons/`,
  `web/assets/`, `backend/public/`, and `old_experiments/`.
- **egui**: header logo is one `egui::Image::from_bytes("bytes://logo.svg")`
  rasterized as a whole; animation fakes a nudge by rotating/scaling the
  entire image for 2 s (`logo_anim_start/until`, `app.rs` ~L2170–2230,
  repaint gate ~L2599). Icons use a cached-tint texture helper in
  `native-gui/src/ui/icons.rs` (resvg via `egui_extras`) that we can mirror.
  The PlayAlarm screen paints its own procedural clock (rings, ticks, hands)
  and only bobs/rotates the whole drawing (`play_alarm.rs` ~L320–390).
- **web**: header logo is `<img src="/logo.svg">` animated by CSS
  `.LogoClock` (`rotation` 2 s loop, `lib.rs` ~L148–170, timeout cleared
  after 2 s); PlayAlarm is `<button class="AlarmClock">` wrapping the same
  `<img>`, animated by CSS `.AlarmClock` (`rotation` 1 s loop). Both spin/
  wobble the entire bitmap-like SVG image; individual parts cannot move.
- Both platforms already have reduced-motion gates: `animations_enabled()`
  (`UNTAMO_REDUCED_MOTION`) on egui, and web should use
  `@media (prefers-reduced-motion: reduce)`.

## Part rig (IDs in the SVG)

Layer order below is the SVG document order (bottom → top). Coordinates are SVG
user units; pivots for non-hand parts should be confirmed visually once and
then kept as constants.

| `id` | Role | Motion / pivot |
|---|---|---|
| `leg_left`, `leg_right` | Legs | Static unless body hops; kick ±8–12° about hip (top of each leg) |
| `face_background` | Clock face | Static |
| `numbers` | Numerals 1–12 | Static |
| `minute_grid` | Minute ticks | Static |
| `bell_holder` | Connecting arc | Recoil upward `0 → 1.2` units (Ring, slightly phase-lagged behind the beat) / `0 → 1.0` (Hello); no downward tilt, so it stays above the bells like the original |
| `frame` | Round body rim | Static; root body gets squash/stretch + hop |
| `hourHand` | Hour hand | Rotate about center pivot ≈ `(111.3, 187.7)`; Ring starts at a random offset 1.8-4 hours from live time, runs the hesitant overshoot/settle choreography over 15 s, then tracks live wall-clock time (Hello keeps its wobble/spin) |
| `minuteHand` | Minute hand | Rotate about center pivot ≈ `(111.3, 187.7)`; Ring starts at a random offset 25-30 minutes from live time, runs the hesitant overshoot/settle choreography over 15 s, then tracks live time continuously |
| `nub` | Center cap | Top layer; static relative to pivot or tiny scale pulse |
| `bell_left`, `bell_right` | Bells | Tilt together ±4° (Ring) / ±3° (Hello) about their mounting points: the struck bell opens outward while the opposite bell tilts inward, which also keeps the right bell clear of the forward clang swing |
| `bell_left_mount`, `bell_right_mount` | Mounting stubs | Base edge fixed on the body rim (`60.82, 98.019` / `161.755, 98.023`); top edge follows half (`MOUNT_FLEX = 0.5`) of the bell's attachment displacement via vertical scale + horizontal shear, so it bends/twists softly from the bell end while the bottom stays rigid |
| `clang` | Striker between bells | Swing up to ±18° (Ring, asymmetric even-harmonic waveform) / ±14° (Hello) at 2× bell frequency; Ring amplitude stays below the ~25.5° bell-collision boundary so it never passes through a bell |

Static artwork can be rendered/drawn as one background layer; only the moving
parts above need per-part sprites/transforms.

## Shared motion spec

One analytic pose function of elapsed seconds, used by both platforms so they
look the same. Pure arithmetic (`sin`/`cos` + fixed matrices), no allocations.

- **Modes**:
  - `Idle` — rest pose (0 cost). Optional later: real-time minute/hour hands
    derived from local time, updated at most once per minute.
  - `Ring` — looping, period `T ≈ 0.8–1.0 s`, two "beats" per cycle.
  - `Hello` — one-shot `1.8–2.0 s` damped burst for header logo click/hover
    (replaces the current whole-image shake).
- **Ring pose** (`τ = elapsed / T`, angles in degrees):
  - root/body: rotate `1.5° · sin(2πτ)`, vertical hop
    `-2.5px · |sin(2πτ)|` (scaled to display size), squash/stretch
    `scale(1 + 0.025·sin(4πτ), 1 - 0.025·sin(4πτ))`.
  - bells: left and right both `+4° · sin(4πτ)` (tilt together so the struck
    bell opens outward and the opposite bell tilts inward).
  - mounting stubs: bottom edge stays fixed at the body rim; top edge follows
    half (`MOUNT_FLEX = 0.5`) of the bell's rotated attachment displacement
    using `scaleY` + `skewX` around the base (≈ `0.94` scale / `±7°` shear at
    the Ring peak), so the stub bends/twists gently from the bell end instead
    of moving rigidly.
  - connecting arc (`bell_holder`): `translateY(-1.2 · |sin(4πτ - 0.12)|)` —
    upward recoil slightly phase-lagged behind the bell beat; it never tilts
    downward into the bells.
  - clang: `-18° · (sin(4πτ) + 0.18 · sin(8πτ))`; the small even harmonic makes
    the strike/recoil asymmetric. At its peak this stays clear of the bell
    silhouettes (collision starts around 25.5°), so the striker stops short
    of/contact with the bell instead of passing through it.
  - legs: left `-5° · sin(4πτ - 0.18)`, right `+5° · sin(4πτ - 0.18)` — a
    short phase lag makes the legs feel grounded while the body bounces.
  - hands: when Ring begins, `random_ring_start` chooses random starting hand
    angles offset from the live angles in either direction: the minute hand
    is 25-30 minutes (150-180°) away and the hour hand is 1.8-4 hours
    (54-120°) away.
    At `elapsed = 0` the hands sit on that random wrong time, then run the
    shared hesitant choreography in `core/src/domain/clock_animation.rs`
    (mirrored by `web/clock-test.html`) over `HAND_SEEK_SECS = 15 s`: each
    hand follows the shortest angular path to the live target with smoothstep
    keyframes, while an independent absolute-degree offset adds a false-start
    twitch, an early backtrack, a target overshoot (minute ≈ +16°, hour
    ≈ +7°), and a decaying oscillation that reaches exactly zero at 15 s.
    Because offsets are absolute rather than scaled by the start-to-live
    delta, the motion remains visible regardless of the chosen start. At and
    after 15 s both hands track the live current time continuously. Keep
    `nub` on top at the pivot. (PlayAlarm passes ring elapsed time and live
    local angles; clock-test does the same from mode start, so pressing Ring
    demonstrates the random-start + 15 s seek-to-current animation.)
- **Hello pose** (`τ = elapsed / T_hello`, envelope `e = sin(πτ)`): root does
  one soft env-shaped bounce (`translateY(-4·e)`, tilt `2°·e`, scale
  `1 ± 0.02·e`); bells `±3° · e · sin(6πτ)` (tilt together), mounting stubs
  follow via the same base-fixed affine map, connecting arc upward lift
  `1.0 · |e · sin(6πτ)|`, clang `∓14° · e · sin(6πτ)`, legs `±5.5° · e · sin(4πτ)`,
  hour hand wobble `±9° · e · sin(4πτ)`, hands one eased full turn; rest at
  start/end.
- **Reduced motion**: return the rest pose when disabled.

## Shared asset prep

- [ ] Pick one canonical SVG source (e.g. `native-gui/assets/icons/alarm-clock.svg`)
      and generate/sync `web/assets/logo.svg` and `native-gui/assets/icons/logo.svg`
      from it in the build (or a checked script) so copies cannot drift;
      remember `backend/public/` is regenerated from `web/dist` by `web/build.sh`.
- [ ] Optimize the SVG once (at build or committed): strip `sodipodi:namedview`,
      inkscape metadata, comments, unused defs; keep the part `id`s, gradients
      and filter references intact. Optionally drop the Gaussian blur filter on
      the frame if it costs raster time; visual check required.
- [ ] Add a small guard/test (script or Rust test) asserting the expected part
      `id`s still exist in the optimized SVG.
- [ ] Decide the part split: static background
      (`leg_left/right` when idle, `face_background`, `numbers`, `minute_grid`,
      `bell_holder`, `frame`) + moving parts (`bell_left`, `bell_right`,
      `clang`, `leg_left/right`, `hourHand`, `minuteHand`, `nub`).

## egui plan (`native-gui/`)

- [ ] Add `native-gui/src/ui/alarm_clock.rs` (module wired in `ui/mod.rs`)
      owning the rig: part IDs, pivots, z-order, pose function, and cached
      sprite textures.
- [ ] Rasterize **once per part**, lazily on first use, keyed by rounded
      `pixels_per_point` (clamped, e.g. `≤ 2.5–3×`, never unbounded DPR):
      parse the SVG with `usvg` once, hide all other groups, render that part
      with `resvg` into a pixmap, crop to tight bounds + ~1–2 px padding to
      avoid bleeding. Cache `TextureHandle`s (context temp cache like
      `ui/icons.rs`, or app state). Drop/replace on scale change; never
      rasterize or parse SVG in the draw loop.
      - Memory sanity: one full-canvas RGBA raster is ~0.27 MB at 1× (222×303)
        and ~1.1 MB at 2×. Tight-cropped part textures pack into roughly one
        clock's worth of pixels; avoid N full-canvas copies (13 × full canvas
        = ~3.5 MB at 1×, ~14 MB at 2×). Atlas packing is optional; if not,
        cap scale and keep textures tight-cropped.
- [ ] Draw via painter as transformed textured quads in original z-order
      (`egui::Shape::Mesh` / painter image with rotated UVs, or `Image::rotate`
      with pivot); the GPU does the transform. Pose returns a fixed-size array
      (`[PartPose; N]`, no heap allocations) and draw reuses/creates only a
      handful of quads per frame (≤ ~8); no string formatting or SVGs in the
      hot path.
- [ ] Respect `crate::app::animations_enabled()` (`UNTAMO_REDUCED_MOTION`):
      rest pose, no repaint requests.
- [ ] Header logo (`app.rs` ~L2170–2230): replace the single-image
      `.rotate(...)`/scale with the rig in `Hello` mode, preserving the
      existing click → toggle settings behavior, hover cursor, sizing, and
      2 s duration. Remove now-unused `logo_anim_start`/`logo_anim_until`
      handling if replaced; keep repaint gated (`request_repaint_after(16ms)`
      only while animating, ~L2599).
- [ ] PlayAlarm (`native-gui/src/ui/play_alarm.rs` ~L320–390): swap the
      procedural clock for the SVG rig in `Ring` mode inside the same
      `clock_size` (170–300 px) circular button area, keeping the radial
      background/button affordance, press-and-hold snooze, `WidgetInfo`
      accessibility label ("Snooze alarm"), and setting the hands initially
      from the alarm time before adding spin/wobble. Request repaints only
      while the ringing screen is visible.
- [ ] Tests/snapshots (kittest): unit tests for the pose function (finite,
      periodic loop boundary continuous, rest pose at t=0, reduced motion
      returns rest, no allocations implied by array return); add/update
      snapshots for a fixed ringing frame and logo `Hello` frame; verify the
      cache holds bounded textures after ring/stop cycles.

## Web plan (`web/`)

- [ ] Inline the optimized clock SVG in a small Leptos component (e.g.
      `web/src/clock.rs`) so parts are DOM-addressable and CSS can target
      `#bell_left`, `#bell_right`, `#clang`, `#leg_left`, `#leg_right`,
      `#hourHand`, `#minuteHand`, `#nub` with transforms. Do **not** use
      `<img>` for animated instances; keep `/logo.svg` for favicon/PWA/static
      uses (`state.rs` icon, etc.) and as fallback.
- [ ] Make IDs collision-safe: either render at most one clock instance per
      view or prefix all `id`/`url(#…)` references (gradients/filters too) per
      instance.
- [ ] Replace animated `<img>` usages:
      - header logo in `web/src/lib.rs` (~L148–170): root clock gets
        `Hello` mode while `logo_animate` is true (~2 s), preserving click →
        Settings and hover/touch triggers; drop `.LogoClock` whole-image
        animation.
      - PlayAlarm in `web/src/pages.rs` (~L1248–1260): inline clock inside the
        same snooze `<button>` (keep size, gradient circle, press/touch
        handlers, `alt` replacement via `aria-label`/`title`); runs `Ring`
        mode while ringing; drop `.AlarmClock` whole-image animation in favor
        of rig transforms (button chrome stays). Optionally set initial hand
        angles from the alarm time via CSS custom properties.
- [ ] CSS-only animation in `web/assets/extra.css` (copied by `web/build.sh`;
      `style.css` is generated, don't edit it): keyframes use only `transform`
      (`rotate`/`translate`/`scale`), explicit pivots via
      `transform-origin: Xpx Ypx` in SVG user units or `transform-box: fill-box`.
      Enable animation only when root has `data-mode="ring"`/`"hello"`; idle =
      no running animation. `@media (prefers-reduced-motion: reduce)` disables
      transforms. No JS `requestAnimationFrame`, no timers, no per-frame DOM
      mutations; mode comes from existing Leptos signals/state. Avoid blanket
      `will-change`; if used, only on the ≤ 8 moving groups while active.
- [ ] Keep the inline SVG optimized and shared: source it from the canonical
      asset (checked-in generated Rust module or `include_str!` on an optimized
      copy) so the wasm/HTML addition stays small; avoid duplicating the full
      30 KB SVG per instance. No new precached file is needed in `sw.js` if the
      SVG is inlined.
- [ ] Verification: DevTools performance/CPU shows idle ≈ 0 animation work,
      `Ring`/`Hello` smooth, memory flat across repeated toggles; touch hold
      snooze and click handlers still work; reduced-motion media emulation
      freezes the clock.

## Guardrails (memory & CPU)

- [ ] No per-frame SVG parsing or `resvg` rasterization anywhere.
- [ ] No pre-rendered frame sequences / sprite sheets (memory waste).
- [ ] No canvas/WebGL/JS animation loops on web; CSS transforms only.
- [ ] No per-frame heap allocations, ID lookups, or SVG/DOM rebuilds.
- [ ] No per-part full-canvas textures: tight-crop and/or atlas; clamp DPR
      scale to a small maximum; assert/log texture count and total bytes.
- [ ] Static layers stay static; only moving parts get transforms.
- [ ] Repaints/animations only active in `Ring` / `Hello`; rest pose costs 0.
- [ ] Respect reduced motion: `UNTAMO_REDUCED_MOTION` (egui) and
      `prefers-reduced-motion` (web).

## Acceptance / verification

- [ ] Unit tests for pose math + egui snapshots updated/passing
      (`cargo test` in `native-gui/`).
- [ ] Web release build passes (`PROFILE=release ./web/build.sh`) and
      `backend/public/` is regenerated from `web/dist`; browser smoke test of
      header + PlayAlarm animations.
- [ ] Side-by-side egui/web visual check: same parts move in the same
      directions, same loop period/amplitudes (minor easing differences OK).
- [ ] Measured budget: egui cached clock textures stay in the low-MB range
      (roughly a single full-canvas clock per scale, not per part × frames);
      web adds no JS runtime loop, no bitmap copies, and negligible wasm size.
