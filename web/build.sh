#!/usr/bin/env bash
set -euo pipefail
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
cd "$SCRIPT_DIR"
PROFILE="${PROFILE:-debug}"
if [ "$PROFILE" = "release" ]; then
  cargo build --offline --release --target wasm32-unknown-unknown
  WASM="target/wasm32-unknown-unknown/release/untamo_web.wasm"
else
  cargo build --offline --target wasm32-unknown-unknown
  WASM="target/wasm32-unknown-unknown/debug/untamo_web.wasm"
fi
rm -rf dist
mkdir -p dist/pkg dist/fonts dist/assets
if [ "$PROFILE" = "release" ]; then
  wasm-bindgen --target web --no-typescript --no-demangle \
    --remove-name-section --remove-producers-section \
    --out-dir dist/pkg "$WASM"
  if command -v wasm-opt >/dev/null 2>&1; then
    wasm-opt -Oz --strip-debug --strip-producers --strip-target-features --converge \
      --enable-nontrapping-float-to-int --enable-bulk-memory --enable-sign-ext \
      --enable-mutable-globals \
      dist/pkg/untamo_web_bg.wasm -o dist/pkg/untamo_web_bg.wasm.opt
    mv dist/pkg/untamo_web_bg.wasm.opt dist/pkg/untamo_web_bg.wasm
  elif command -v wasm-strip >/dev/null 2>&1; then
    wasm-strip dist/pkg/untamo_web_bg.wasm
  fi
  # Minify the wasm-bindgen JS glue before Brotli sidecars are generated.
  JS_GLUE="dist/pkg/untamo_web.js"
  JS_MINIFIER="$SCRIPT_DIR/../tools/js-minifier/Cargo.toml"
  if cargo run --quiet --offline --release --manifest-path "$JS_MINIFIER" -- "$JS_GLUE" "$JS_GLUE.min"; then
    mv "$JS_GLUE.min" "$JS_GLUE"
  elif command -v esbuild >/dev/null 2>&1; then
    rm -f "$JS_GLUE.min"
    esbuild "$JS_GLUE" --minify --legal-comments=none --target=es2020 --outfile="$JS_GLUE.min" >/dev/null
    mv "$JS_GLUE.min" "$JS_GLUE"
  elif [ -x "node_modules/.bin/esbuild" ]; then
    rm -f "$JS_GLUE.min"
    node_modules/.bin/esbuild "$JS_GLUE" --minify --legal-comments=none --target=es2020 --outfile="$JS_GLUE.min" >/dev/null
    mv "$JS_GLUE.min" "$JS_GLUE"
  elif command -v terser >/dev/null 2>&1; then
    rm -f "$JS_GLUE.min"
    terser "$JS_GLUE" --compress --mangle --module -o "$JS_GLUE.min"
    mv "$JS_GLUE.min" "$JS_GLUE"
  elif command -v uglifyjs >/dev/null 2>&1; then
    rm -f "$JS_GLUE.min"
    uglifyjs "$JS_GLUE" --compress --mangle --module -o "$JS_GLUE.min"
    mv "$JS_GLUE.min" "$JS_GLUE"
  else
    rm -f "$JS_GLUE.min"
    echo "warning: Rust JS minifier and external minifiers unavailable; leaving untamo_web.js unminified" >&2
  fi
else
  wasm-bindgen --target web --no-typescript --out-dir dist/pkg "$WASM"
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
  for file in \
    dist/pkg/untamo_web_bg.wasm \
    dist/pkg/untamo_web.js \
    dist/style.css \
    dist/extra.css \
    dist/assets/emoji-data.cbor \
    dist/logo.svg \
    dist/favicon.svg \
    dist/manifest.webmanifest \
    dist/sw.js \
    dist/index.html; do
    if [ -f "$file" ]; then
      brotli -f -q 11 -w 24 -n -o "$file.br" "$file"
      chmod 0644 "$file.br"
    fi
  done
  echo "Precompressed release assets with Brotli (quality 11, window 24)"
fi
if [ "$PROFILE" = "release" ] && command -v zstd >/dev/null 2>&1 && [ -f dist/assets/emoji-data.cbor ]; then
  zstd --ultra -22 --no-check -q -f -o dist/assets/emoji-data.cbor.zst dist/assets/emoji-data.cbor
  chmod 0644 dist/assets/emoji-data.cbor.zst
  echo "Precompressed emoji CBOR with zstd (ultra level 22)"
fi
echo "Built web/dist ($PROFILE)"
