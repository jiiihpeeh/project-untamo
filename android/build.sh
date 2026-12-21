#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"
NATIVE_GUI_DIR="$REPO_ROOT/native-gui"
ANDROID_DIR="$SCRIPT_DIR"

ANDROID_HOME="${ANDROID_HOME:-${ANDROID_SDK_ROOT:-$HOME/Android/Sdk}}"
if [[ -z "${ANDROID_NDK_HOME:-}" ]]; then
    if [[ -d "$ANDROID_HOME/ndk/28.2.13676358" ]]; then
        ANDROID_NDK_HOME="$ANDROID_HOME/ndk/28.2.13676358"
    else
        ANDROID_NDK_HOME="$(find "$ANDROID_HOME/ndk" -mindepth 1 -maxdepth 1 -type d | sort -V | tail -1)"
    fi
fi
export ANDROID_HOME ANDROID_NDK_HOME

if [[ ! -d "$ANDROID_NDK_HOME" ]]; then
    echo "Android NDK not found. Set ANDROID_NDK_HOME or install an NDK under $ANDROID_HOME/ndk." >&2
    exit 1
fi
if ! command -v cargo-ndk >/dev/null 2>&1; then
    echo "cargo-ndk is required: cargo install cargo-ndk --locked" >&2
    exit 1
fi

PROFILE="${PROFILE:-debug}"
NDK_PLATFORM="${NDK_PLATFORM:-26}"
if [[ "$PROFILE" == "release" ]]; then
    CARGO_PROFILE_ARGS=(--release)
    GRADLE_TARGET="${GRADLE_TARGET:-assembleRelease}"
else
    CARGO_PROFILE_ARGS=()
    GRADLE_TARGET="${GRADLE_TARGET:-assembleDebug}"
fi
# Build all supported Android ABIs at once by default and emit one split APK
# per ABI. Pass explicit ABI names to limit the build, or ABI_SPLITS=0 for a
# single universal APK.
ABI_SPLITS="${ABI_SPLITS:-1}"

if [[ $# -gt 0 ]]; then
    ABIS=("$@")
else
    ABIS=(arm64-v8a armeabi-v7a x86_64)
fi

NDK_BIN_DIR="$(find "$ANDROID_NDK_HOME/toolchains/llvm/prebuilt" -mindepth 1 -maxdepth 2 -type d -name bin | head -1)"
NDK_SYSROOT_LIB_DIR="$(dirname "$NDK_BIN_DIR")/sysroot/usr/lib"

abi_to_triple() {
    case "$1" in
        arm64-v8a) echo "aarch64-linux-android" ;;
        armeabi-v7a) echo "arm-linux-androideabi" ;;
        x86_64) echo "x86_64-linux-android" ;;
        x86) echo "i686-linux-android" ;;
        *) echo "Unsupported ABI: $1" >&2; exit 1 ;;
    esac
}

ndk_target_args=()
for abi in "${ABIS[@]}"; do
    ndk_target_args+=(-t "$abi")
done

JNI_DIR="$ANDROID_DIR/app/src/main/jniLibs"
rm -rf "$JNI_DIR"
(
    cd "$NATIVE_GUI_DIR"
    cargo ndk "${ndk_target_args[@]}" -P "$NDK_PLATFORM" -o "$JNI_DIR" build --locked --lib "${CARGO_PROFILE_ARGS[@]}"
)

for abi in "${ABIS[@]}"; do
    triple="$(abi_to_triple "$abi")"
    so="$JNI_DIR/$abi/libuntamo_egui.so"
    if [[ -x "$NDK_BIN_DIR/llvm-strip" ]]; then
        "$NDK_BIN_DIR/llvm-strip" --strip-debug "$so" || true
    fi
    cxx_shared="$NDK_SYSROOT_LIB_DIR/$triple/libc++_shared.so"
    if [[ -f "$cxx_shared" ]]; then
        cp "$cxx_shared" "$JNI_DIR/$abi/libc++_shared.so"
    else
        echo "Warning: libc++_shared.so not found for $abi at $cxx_shared" >&2
    fi
done

GRADLE_ARGS=(--console=plain)
if [[ "$ABI_SPLITS" == "1" ]]; then
    GRADLE_ARGS+=(-PuntamoAbiSplits=true)
fi

cd "$ANDROID_DIR"
./gradlew "$GRADLE_TARGET" "${GRADLE_ARGS[@]}"

OUTPUT_DIR="$ANDROID_DIR/app/build/outputs"
echo "Android build complete (profile=$PROFILE, ABIs=${ABIS[*]})."
case "$GRADLE_TARGET" in
    *[Bb]undle*)
        if [[ -d "$OUTPUT_DIR/bundle/$PROFILE" ]]; then
            for aab in "$OUTPUT_DIR/bundle/$PROFILE"/*.aab; do
                [[ -f "$aab" ]] && echo "  AAB: $aab"
            done
        fi
        ;;
    *)
        if [[ -d "$OUTPUT_DIR/apk/$PROFILE" ]]; then
            for apk in "$OUTPUT_DIR/apk/$PROFILE"/*.apk; do
                [[ -f "$apk" ]] && echo "  APK: $apk"
            done
        fi
        ;;
esac
