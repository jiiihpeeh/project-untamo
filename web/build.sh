#!/usr/bin/env bash
set -euo pipefail
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
cd "$SCRIPT_DIR"
PROFILE="${PROFILE:-debug}"
MODE="${UNTAMO_WEB_MODE:-split}"
SPLITTER="$SCRIPT_DIR/../tools/wasm-splitter/Cargo.toml"

case "$MODE" in
  split | standard) ;;
  *)
    echo "unknown web mode: $MODE (expected split or standard)" >&2
    exit 1
    ;;
esac

rm -rf dist
mkdir -p dist/pkg dist/fonts dist/assets

minify_js() {
  local js_glue="$1"
  local js_minifier="$SCRIPT_DIR/../tools/js-minifier/Cargo.toml"
  if cargo run --quiet --offline --release --manifest-path "$js_minifier" -- "$js_glue" "$js_glue.min"; then
    mv "$js_glue.min" "$js_glue"
  elif command -v esbuild >/dev/null 2>&1; then
    rm -f "$js_glue.min"
    esbuild "$js_glue" --minify --legal-comments=none --target=es2020 --outfile="$js_glue.min" >/dev/null
    mv "$js_glue.min" "$js_glue"
  elif [ -x "node_modules/.bin/esbuild" ]; then
    rm -f "$js_glue.min"
    node_modules/.bin/esbuild "$js_glue" --minify --legal-comments=none --target=es2020 --outfile="$js_glue.min" >/dev/null
    mv "$js_glue.min" "$js_glue"
  elif command -v terser >/dev/null 2>&1; then
    rm -f "$js_glue.min"
    terser "$js_glue" --compress --mangle --module -o "$js_glue.min"
    mv "$js_glue.min" "$js_glue"
  elif command -v uglifyjs >/dev/null 2>&1; then
    rm -f "$js_glue.min"
    uglifyjs "$js_glue" --compress --mangle --module -o "$js_glue.min"
    mv "$js_glue.min" "$js_glue"
  else
    rm -f "$js_glue.min"
    echo "warning: Rust JS minifier and external minifiers unavailable; leaving JS unminified" >&2
  fi
}

optimize_wasm() {
  local file="$1"
  if command -v wasm-opt >/dev/null 2>&1; then
    wasm-opt -Oz --strip-debug --strip-producers --strip-target-features --converge \
      --enable-nontrapping-float-to-int --enable-bulk-memory --enable-sign-ext \
      --enable-mutable-globals \
      "$file" -o "$file.opt"
    mv "$file.opt" "$file"
  elif command -v wasm-strip >/dev/null 2>&1; then
    wasm-strip "$file"
  fi
}

if [ "$MODE" = "split" ]; then
  CARGO_FLAGS=()
else
  CARGO_FLAGS=(--no-default-features)
fi
PROFILE_ARG=""
if [ "$PROFILE" = "release" ]; then
  PROFILE_ARG="--release"
  WASM="target/wasm32-unknown-unknown/release/untamo_web.wasm"
  SPLIT_MAIN="target/wasm32-unknown-unknown/release/untamo_web_split.wasm"
else
  WASM="target/wasm32-unknown-unknown/debug/untamo_web.wasm"
  SPLIT_MAIN="target/wasm32-unknown-unknown/debug/untamo_web_split.wasm"
fi
RUSTFLAGS="${RUSTFLAGS:+$RUSTFLAGS }-Clink-args=--emit-relocs" \
  cargo build --offline $PROFILE_ARG --target wasm32-unknown-unknown "${CARGO_FLAGS[@]}"

cargo run --quiet --offline --release --manifest-path "$SPLITTER" -- \
  "$WASM" "$SCRIPT_DIR/dist/pkg" "$SCRIPT_DIR/$SPLIT_MAIN" \
  "./untamo_web.js" "./__wasm_split.js"

if [ "$PROFILE" = "release" ]; then
  wasm-bindgen --target web --no-typescript --no-demangle \
    --keep-lld-exports --remove-name-section --remove-producers-section \
    --out-name untamo_web \
    --out-dir dist/pkg "$SPLIT_MAIN"
else
  wasm-bindgen --target web --no-typescript --keep-lld-exports \
    --out-name untamo_web \
    --out-dir dist/pkg "$SPLIT_MAIN"
fi

if [ "$PROFILE" = "release" ]; then
  while IFS= read -r -d '' file; do
    optimize_wasm "$file"
  done < <(find dist/pkg -maxdepth 1 -type f -name '*.wasm' -print0)
  minify_js dist/pkg/untamo_web.js
  minify_js dist/pkg/__wasm_split.js
fi

cp index.html dist/index.html
cp assets/style.css dist/style.css
cp assets/extra.css dist/extra.css
cp assets/Inter.woff2 dist/fonts/Inter.woff2
cp assets/favicon.svg dist/favicon.svg
cp ../native-gui/assets/icons/alarm-clock.svg dist/logo.svg
cp assets/icon-128.png dist/icon-128.png
cp assets/icon-192.png dist/icon-192.png
cp assets/icon-512.png dist/icon-512.png
cp assets/manifest.webmanifest dist/manifest.webmanifest
cp assets/sw.js dist/sw.js
cp assets/emoji-data.cbor dist/assets/emoji-data.cbor

if [ "$PROFILE" = "release" ] && command -v brotli >/dev/null 2>&1; then
  while IFS= read -r -d '' file; do
    case "$file" in
      *.br | *.zst | *.png | *.woff2) continue ;;
    esac
    brotli -f -q 11 -w 24 -n -o "$file.br" "$file"
    chmod 0644 "$file.br"
  done < <(find dist -type f -print0)
  echo "Precompressed release assets with Brotli (quality 11, window 24)"
fi
if [ "$PROFILE" = "release" ] && command -v zstd >/dev/null 2>&1 && [ -f dist/assets/emoji-data.cbor ]; then
  zstd --ultra -22 --no-check -q -f -o dist/assets/emoji-data.cbor.zst dist/assets/emoji-data.cbor
  chmod 0644 dist/assets/emoji-data.cbor.zst
  echo "Precompressed emoji CBOR with zstd (ultra level 22)"
fi
echo "Built web/dist ($PROFILE; mode: $MODE)"
