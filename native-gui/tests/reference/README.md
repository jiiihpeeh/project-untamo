# Frontend reference screenshots

Browser captures used for visual comparison with the native `egui` goldens in
`native-gui/tests/snapshots/`.

## Capture sets

- `*.png` + `manifest.json` (this directory): legacy TypeScript + Preact +
  DaisyUI baseline captured from the archived `old_experiments/front/` on
  2026-12-20 and kept unchanged for web migration comparison.
- `leptos/*.png` + `leptos/manifest.json`: current Leptos 0.8 CSR web frontend
  served by `backend`, covering the same 13 states, viewports, and themes.

## Reproduce Leptos captures

`capture.mjs` uses only Node 22 built-ins (Chrome DevTools Protocol, `fetch`,
and `WebSocket`) plus Chrome/Chromium. No npm install or Vite dev server is
needed.

1. Build and serve the current Leptos assets from `backend`. The backend embeds
   `backend/public/` at compile time, so after web changes run the root
   `./build.sh` (or copy `web/dist/` into `backend/public/` and rebuild the
   backend).
2. Start a temporary backend on port 3002 with an isolated database seeded with
   `demo@example.com` / `Correct-Horse-Battery-Staple-77!`, devices `Desktop` +
   `Phone`, and two `Once` alarms:
   - `Morning alarm` 07:30 on 2099-01-01 (`Desktop`)
   - `Evening alarm` 19:10 on 2099-01-02 (`Desktop`)
3. From the repository root:
   ```bash
   UNTAMO_REF_SERVER=http://127.0.0.1:3002 \
   node native-gui/tests/reference/capture.mjs
   ```

Optional environment variables: `UNTAMO_REF_FRONT` (defaults to the server
URL), `UNTAMO_REF_OUT` (defaults to `native-gui/tests/reference/leptos`),
`UNTAMO_REF_EMAIL`, `UNTAMO_REF_PASSWORD`, and `UNTAMO_CHROME`.

`capture.mjs` logs in as the demo user, selects `Desktop` on Welcome, opens
modals through the UI controls, waits for fonts and toasts to settle, disables
animations/transitions through injected CSS, bypasses the service worker, and
writes PNGs plus `manifest.json` (viewport, theme, seed data, state notes).

## Comparison notes

- Pixel-perfect diffs are not automated: the web reference uses HTML/CSS/Tailwind
  while `egui` paints widgets itself. Compare layout, copy, spacing, and colors
  manually; `threshold`-based comparisons would mostly measure font and icon
  rasterization differences.
- Compare the legacy TypeScript baseline with `leptos/` for web migration
  parity, and use `leptos/` for current web-vs-native visual review.
- **Logo:** the legacy TypeScript baseline still shows the older alarm-clock
  artwork; the current Leptos and native apps use the updated `kello.svg` logo.
- **Narrow Settings modal:** the legacy TS modal keeps a wide two-column table
  and overflows/clips horizontally on a 390px viewport; the current Leptos web
  and native apps stack rows and controls for narrow screens.
- **Add Alarm modal:** the legacy TS form uses a dense multi-column HTML grid;
  the current Leptos web and native apps stack fields responsively while keeping
  the same controls.
- **Android-only settings:** permission, alarm-channel, battery-optimization,
  and background-sync rows exist only in the native Android app.
- **Toast/theme behavior** matches semantically; exact shadow/radius/font
  metrics differ slightly due to browser CSS vs egui painting.
