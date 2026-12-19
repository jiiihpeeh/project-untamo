#!/bin/sh

# Create BUILD constant as a directory name
#get script directory
SCRIPT_DIR="$(dirname "$(readlink -f "$0")")"
BUILD=$SCRIPT_DIR/"build-project"
FRONT=$SCRIPT_DIR/"front"
BACK=$SCRIPT_DIR/"back_rust"
AMD64LINUX="untamoserver-amd64_linux"
AMD64WINDOWS="untamoserver-amd64_windows"
ARM64LINUX="untamoserver-arm64_linux"

echo "Building the project..."

# Build web frontend in ./front
cd "$FRONT" || exit
npm install
npm run build

# Copy the built frontend into the Rust backend's public directory
cd "$BACK" || exit
mkdir -p public
rm -rf "$BACK/public"/*
cp -r "$FRONT/dist/"* "$BACK/public/"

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

    mkdir -p "$BUILD/$NAME"
    cp "$BACK/$BINARY" "$BUILD/$NAME/$NAME"
    cp -r "$BACK/public" "$BUILD/$NAME/public"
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
