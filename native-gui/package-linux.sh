#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"
PROFILE="${PROFILE:-release}"
VERSION="${UNTAMO_VERSION:-$(sed -n 's/^version = "\(.*\)"/\1/p' "$SCRIPT_DIR/Cargo.toml" | head -n1)}"
ARCH="$(uname -m)"
OUT_NAME="untamo-desktop-linux-${ARCH}-${VERSION}"
BUILD_DIR="$ROOT/build-project"
OUT_DIR="$BUILD_DIR/$OUT_NAME"

cd "$SCRIPT_DIR"
if [ "$PROFILE" = "release" ]; then
  cargo build --offline --release --bin untamo
  BIN="target/release/untamo"
else
  cargo build --offline --bin untamo
  BIN="target/debug/untamo"
fi

rm -rf "$OUT_DIR"
mkdir -p "$OUT_DIR/icons"
cp "$BIN" "$OUT_DIR/untamo"
chmod 0755 "$OUT_DIR/untamo"
cp assets/icons/icon-32.png "$OUT_DIR/icons/untamo-32.png"
cp assets/icons/icon-128.png "$OUT_DIR/icons/untamo-128.png"
if [ -f "$ROOT/web/assets/icon-192.png" ]; then
  cp "$ROOT/web/assets/icon-192.png" "$OUT_DIR/icons/untamo-192.png"
fi
if [ -f "$ROOT/web/assets/icon-512.png" ]; then
  cp "$ROOT/web/assets/icon-512.png" "$OUT_DIR/icons/untamo-512.png"
fi

cat > "$OUT_DIR/untamo.desktop" <<'EOF'
[Desktop Entry]
Type=Application
Version=1.0
Name=Untamo
Comment=Alarm clock
Exec=untamo
Icon=untamo
Terminal=false
Categories=Utility;Clock;
StartupNotify=true
StartupWMClass=untamo
EOF

cat > "$OUT_DIR/untamo-autostart.desktop" <<'EOF'
[Desktop Entry]
Type=Application
Version=1.0
Name=Untamo
Comment=Alarm clock (background)
Exec=untamo --background
Icon=untamo
Terminal=false
X-GNOME-Autostart-enabled=true
Hidden=false
EOF

cat > "$OUT_DIR/README.txt" <<'EOF'
Untamo desktop (Linux, native Wayland)

Install for the current user:

    ./install.sh

Install under another prefix:

    ./install.sh --prefix "$HOME/.local"

The installer copies the binary to <prefix>/bin/untamo, installs the desktop
entry and hicolor icons, and adds an XDG autostart entry that starts
`untamo --background` hidden in the tray at login. At runtime the app also
refreshes that autostart entry on normal launches (set
UNTAMO_DISABLE_AUTOSTART=1 to opt out, or UNTAMO_EGUI_STATE for an isolated
state file).

The desktop build targets native Wayland and requires a Vulkan-capable wgpu
adapter. Closing the window hides to the tray; alarms ring from the persisted
snapshot even if the server is unreachable and survive suspend/resume and
timezone/DST changes. Choosing Quit launches a detached background scheduler
that keeps alarms/timers and periodic syncs running and relaunches the app when
an alarm or timer is due; reopening the app stops the scheduler automatically.
EOF

cat > "$OUT_DIR/install.sh" <<'EOF'
#!/usr/bin/env sh
set -eu

SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
PREFIX="${HOME}/.local"
while [ "$#" -gt 0 ]; do
  case "$1" in
    --prefix)
      [ "$#" -ge 2 ] || { echo "--prefix requires a directory" >&2; exit 2; }
      PREFIX="$2"
      shift 2
      ;;
    -h|--help)
      echo "Usage: ./install.sh [--prefix DIR]"
      exit 0
      ;;
    *)
      echo "unknown argument: $1" >&2
      exit 2
      ;;
  esac
done

BIN_DIR="$PREFIX/bin"
APP_DIR="$PREFIX/share/applications"
ICON_BASE="$PREFIX/share/icons/hicolor"
CONFIG_DIR="${XDG_CONFIG_HOME:-$HOME/.config}"
AUTOSTART_DIR="$CONFIG_DIR/autostart"

mkdir -p "$BIN_DIR" "$APP_DIR" "$AUTOSTART_DIR"
cp "$SCRIPT_DIR/untamo" "$BIN_DIR/untamo"
chmod 0755 "$BIN_DIR/untamo"

for size in 32 128 192 512; do
  src="$SCRIPT_DIR/icons/untamo-$size.png"
  if [ -f "$src" ]; then
    dir="$ICON_BASE/${size}x${size}/apps"
    mkdir -p "$dir"
    cp "$src" "$dir/untamo.png"
  fi
done

escaped="$BIN_DIR/untamo"
escaped="$(printf '%s' "$escaped" | sed 's/\\/\\\\/g; s/"/\\"/g')"
sed "s|^Exec=untamo$|Exec=\"$escaped\"|" "$SCRIPT_DIR/untamo.desktop" > "$APP_DIR/untamo.desktop"
sed "s|^Exec=untamo --background$|Exec=\"$escaped\" --background|" \
  "$SCRIPT_DIR/untamo-autostart.desktop" > "$AUTOSTART_DIR/untamo.desktop"

echo "Installed Untamo to $BIN_DIR/untamo"
echo "Desktop entry: $APP_DIR/untamo.desktop"
echo "Autostart entry: $AUTOSTART_DIR/untamo.desktop"
EOF
chmod 0755 "$OUT_DIR/install.sh"

mkdir -p "$BUILD_DIR"
tar -C "$BUILD_DIR" -cJf "$BUILD_DIR/$OUT_NAME.tar.xz" "$OUT_NAME"
if command -v sha256sum >/dev/null 2>&1; then
  (cd "$BUILD_DIR" && sha256sum "$OUT_NAME.tar.xz" > "$OUT_NAME.tar.xz.sha256")
fi
rm -rf "$OUT_DIR"
echo "Desktop package: $BUILD_DIR/$OUT_NAME.tar.xz"
