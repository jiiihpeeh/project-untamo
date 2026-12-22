#!/bin/sh

# Create BUILD constant as a directory name
#get script directory
SCRIPT_DIR="$(dirname "$(readlink -f "$0")")"
BUILD=$SCRIPT_DIR/"build-project"
BACK=$SCRIPT_DIR/"backend"
AMD64LINUX="untamoserver-amd64_linux"
AMD64WINDOWS="untamoserver-amd64_windows"
ARM64LINUX="untamoserver-arm64_linux"

echo "Building the project..."

# Build the Leptos/WASM web frontend in ./web
cd "$SCRIPT_DIR/web" || exit
PROFILE=release ./build.sh || exit 1

# Copy the built frontend into the Rust backend's public directory while
# preserving the static emoji dataset used by the egui build.
cd "$BACK" || exit
mkdir -p public/assets
EMOJI_BACKUP=""
if [ -f public/assets/emoji-data.json ]; then
    EMOJI_BACKUP=$(mktemp)
    cp public/assets/emoji-data.json "$EMOJI_BACKUP"
fi
rm -rf "$BACK/public"/*
mkdir -p public/assets
if [ -n "$EMOJI_BACKUP" ]; then
    cp "$EMOJI_BACKUP" public/assets/emoji-data.json
    chmod 0644 public/assets/emoji-data.json
    rm -f "$EMOJI_BACKUP"
fi
cp -r "$SCRIPT_DIR/web/dist/"* "$BACK/public/"
if command -v brotli >/dev/null 2>&1 && [ -f public/assets/emoji-data.json ]; then
    brotli -f -q 11 -w 24 -n -o public/assets/emoji-data.json.br public/assets/emoji-data.json
    chmod 0644 public/assets/emoji-data.json.br
fi

# Build the Rust backend (Laravel for Rust / Axum)
if command -v cargo >/dev/null 2>&1; then
    cargo build --release || exit 1

    HOST_TRIPLE=$(rustc -vV | awk '/host:/ {print $2}')
    case "$HOST_TRIPLE" in
        *windows*)
            NAME=$AMD64WINDOWS
            BINARY="target/release/untamo_server.exe"
            ;;
        aarch64*)
            NAME=$ARM64LINUX
            BINARY="target/release/untamo_server"
            ;;
        *)
            NAME=$AMD64LINUX
            BINARY="target/release/untamo_server"
            ;;
    esac

    rm -rf "$BUILD/$NAME"
    mkdir -p "$BUILD/$NAME"
    cp "$BACK/$BINARY" "$BUILD/$NAME/$NAME"
    cp "$BACK/.env.example" "$BUILD/$NAME/.env.example"
    if command -v strip >/dev/null 2>&1 && [ "${HOST_TRIPLE#*windows}" = "$HOST_TRIPLE" ]; then
        strip "$BUILD/$NAME/$NAME"
    fi
    if command -v upx >/dev/null 2>&1 && [ "${HOST_TRIPLE#*windows}" = "$HOST_TRIPLE" ]; then
        upx "$BUILD/$NAME/$NAME"
    fi
else
    echo "Skipping Rust build. Please ensure Cargo is installed."
fi

if [ "$(uname -s)" = "Linux" ] && [ -x "$SCRIPT_DIR/native-gui/package-linux.sh" ]; then
    echo "Packaging Linux desktop client..."
    PROFILE=release "$SCRIPT_DIR/native-gui/package-linux.sh" || exit 1
fi

if [ "${UNTAMO_BUILD_ANDROID:-0}" = "1" ] && [ -x "$SCRIPT_DIR/android/build.sh" ]; then
    echo "Building and packaging Android release artifacts..."
    (cd "$SCRIPT_DIR" && PROFILE=release ./android/build.sh) || exit 1
    ANDROID_VERSION=$(sed -n 's/^VERSION_NAME=//p' "$SCRIPT_DIR/android/version.properties" | tr -d '\r')
    [ -n "$ANDROID_VERSION" ] || ANDROID_VERSION="0.1.0"
    ANDROID_DIR="$BUILD/untamo-android-$ANDROID_VERSION"
    rm -rf "$ANDROID_DIR"
    mkdir -p "$ANDROID_DIR"
    cp "$SCRIPT_DIR/android/app/build/outputs/apk/release/"*.apk "$ANDROID_DIR/" 2>/dev/null || true
    cp "$SCRIPT_DIR/android/app/build/outputs/bundle/release/"*.aab "$ANDROID_DIR/" 2>/dev/null || true
    if command -v tar >/dev/null 2>&1; then
        tar -C "$BUILD" -cJf "$BUILD/untamo-android-$ANDROID_VERSION.tar.xz" "untamo-android-$ANDROID_VERSION"
        rm -rf "$ANDROID_DIR"
    fi
fi

cd "$BUILD" || exit

# Compress build folders
if command -v tar >/dev/null; then
    for ARCHIVE in "$AMD64LINUX" "$ARM64LINUX"; do
        if [ -d "$ARCHIVE" ]; then
            tar -cvJf "./$ARCHIVE.tar.xz" "./$ARCHIVE"
        fi
    done
fi

if command -v zip >/dev/null; then
    if [ -d "$AMD64WINDOWS" ]; then
        zip -r "./$AMD64WINDOWS.zip" "./$AMD64WINDOWS"
    fi
fi

# Remove build folders
for DIR in "$AMD64LINUX" "$AMD64WINDOWS" "$ARM64LINUX"; do
    rm -rf "./$DIR"
done

# Record checksums for release archives when sha256sum is available.
if command -v sha256sum >/dev/null 2>&1; then
    rm -f SHA256SUMS
    for ARCHIVE in *.tar.xz *.zip; do
        if [ -f "$ARCHIVE" ]; then
            sha256sum "$ARCHIVE" >> SHA256SUMS
        fi
    done
    if [ -f SHA256SUMS ]; then
        echo "Wrote $BUILD/SHA256SUMS"
    fi
fi
