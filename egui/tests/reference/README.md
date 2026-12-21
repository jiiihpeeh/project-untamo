# TypeScript frontend reference screenshots

Baseline screenshots of the live `old_experiments/front/` (TypeScript + Preact + DaisyUI) UI
captured with Puppeteer for visual comparison against the native `egui`
goldens in `egui/crates/untamo-egui/tests/snapshots/`.

## Reproduce

1. Start a temporary `backend` server on port 3002 using a copy of the test
   database with the seeded demo account and two `Once` alarms
   (`Morning alarm` 07:30 on 2099-01-01, `Evening alarm` 19:10 on 2099-01-02,
   devices `Desktop` + `Phone`).
2. Build and preview the frontend:
   ```bash
   cd front
   npm run build
   ./node_modules/.bin/vite preview --host 127.0.0.1 --port 5192
   ```
3. From the repository root:
   ```bash
   UNTAMO_REF_FRONT=http://127.0.0.1:5192 \
   UNTAMO_REF_SERVER=http://127.0.0.1:3002 \
   node egui/tests/reference/capture.mjs
   ```

`capture.mjs` logs in as `demo@example.com`, sets the current device, opens
the modals through the exposed zustand store, waits for toasts to clear, and
writes PNGs plus `manifest.json` (viewport, theme, seed data, state notes).
Animations/transitions are disabled through injected CSS for deterministic
captures.

## Comparison notes

- Pixel-perfect diffs are not automated: the reference uses HTML/CSS/Tailwind
  while `egui` paints widgets itself. Compare layout, copy, spacing, and colors
  manually; `threshold`-based comparisons would mostly measure font and icon
  rasterization differences.
- **Logo:** `old_experiments/front/` still shows the older alarm-clock artwork; the native app
  uses the updated `kello.svg` logo per a later request.
- **Narrow Settings modal:** the TS modal keeps a wide two-column table and
  overflows/clips horizontally on a 390px viewport; the native app
  intentionally uses stacked rows, stretched controls, and full-width actions
  on narrow screens.
- **Add Alarm modal:** the TS form uses a dense multi-column HTML grid; the
  native app stacks fields responsively while keeping the same controls.
- **Android-only settings:** permission, alarm-channel, battery-optimization,
  and background-sync rows exist only in the native Android app.
- **Toast/theme behavior** matches semantically; exact shadow/radius/font
  metrics differ slightly due to egui painting.
