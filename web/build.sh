#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"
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
  if command -v esbuild >/dev/null 2>&1; then
    esbuild "$JS_GLUE" --minify --legal-comments=none --target=es2020 --outfile="$JS_GLUE.min" >/dev/null
    mv "$JS_GLUE.min" "$JS_GLUE"
  elif [ -x "../front/node_modules/.bin/esbuild" ]; then
    ../front/node_modules/.bin/esbuild "$JS_GLUE" --minify --legal-comments=none --target=es2020 --outfile="$JS_GLUE.min" >/dev/null
    mv "$JS_GLUE.min" "$JS_GLUE"
  elif command -v terser >/dev/null 2>&1; then
    terser "$JS_GLUE" --compress --mangle --module -o "$JS_GLUE.min"
    mv "$JS_GLUE.min" "$JS_GLUE"
  elif command -v uglifyjs >/dev/null 2>&1; then
    uglifyjs "$JS_GLUE" --compress --mangle --module -o "$JS_GLUE.min"
    mv "$JS_GLUE.min" "$JS_GLUE"
  else
    echo "warning: no JS minifier found (esbuild/terser/uglifyjs); leaving untamo_web.js unminified" >&2
  fi
else
  wasm-bindgen --target web --no-typescript --out-dir dist/pkg "$WASM"
fi
cp index.html dist/index.html
cp assets/style.css dist/style.css
cp assets/extra.css dist/extra.css
cp assets/Inter.woff2 dist/fonts/Inter.woff2
cp assets/favicon.svg dist/favicon.svg
cp assets/logo.svg dist/logo.svg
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
