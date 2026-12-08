#!/usr/bin/env bash
set -euo pipefail

VERSION="${VERSION:-2.0.0}"
APPIMAGE_ARCH="${APPIMAGE_ARCH:-$(uname -m)}"
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
LINUX_ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"
BIN_DIR="${BIN_DIR:-/tmp/litewall-linux-target/release}"
QML_DIR="${QML_DIR:-/tmp/litewall-qml-build/qml/com/hasib/litewallpaper}"
OUT_DIR="${OUT_DIR:-$LINUX_ROOT/dist}"
TOOL_CACHE="${APPIMAGETOOL_CACHE:-/tmp/appimagetool-${APPIMAGE_ARCH}.AppImage}"

for f in litewallpaper litewallpaper-runtime litewallpaper-player; do
  if [[ ! -f "$BIN_DIR/$f" ]]; then
    echo "Missing binary: $BIN_DIR/$f" >&2
    exit 1
  fi
done
if [[ ! -f "$QML_DIR/liblitewallqml.so" || ! -f "$QML_DIR/qmldir" ]]; then
  echo "Missing QML plugin artifacts in: $QML_DIR" >&2
  exit 1
fi

STAGE_PARENT="$(mktemp -d)"
trap 'rm -rf "$STAGE_PARENT"' EXIT

APPDIR="$STAGE_PARENT/LiteWallpaper.AppDir"
mkdir -p \
  "$APPDIR/usr/bin" \
  "$APPDIR/usr/lib/qt6/qml/com/hasib/litewallpaper" \
  "$APPDIR/usr/share/plasma/wallpapers/com.hasib.litewallpaper" \
  "$APPDIR/usr/share/lite-wallpaper/plasma5/com.hasib.litewallpaper" \
  "$APPDIR/usr/share/kwin/scripts/com.hasib.litewallpaper.watcher" \
  "$APPDIR/usr/share/applications" \
  "$APPDIR/usr/share/metainfo" \
  "$OUT_DIR"

for f in litewallpaper litewallpaper-runtime litewallpaper-player; do
  install -m 0755 "$BIN_DIR/$f" "$APPDIR/usr/bin/$f"
  if command -v strip >/dev/null 2>&1; then
    strip --strip-unneeded "$APPDIR/usr/bin/$f" || true
  fi
done

install -m 0755 "$QML_DIR/liblitewallqml.so" \
  "$APPDIR/usr/lib/qt6/qml/com/hasib/litewallpaper/liblitewallqml.so"
if command -v strip >/dev/null 2>&1; then
  strip --strip-unneeded \
    "$APPDIR/usr/lib/qt6/qml/com/hasib/litewallpaper/liblitewallqml.so" || true
fi
tr -d '\r' <"$QML_DIR/qmldir" \
  >"$APPDIR/usr/lib/qt6/qml/com/hasib/litewallpaper/qmldir"
chmod 0644 "$APPDIR/usr/lib/qt6/qml/com/hasib/litewallpaper/qmldir"

cp -a "$LINUX_ROOT/plasma/package-plasma6/." \
  "$APPDIR/usr/share/plasma/wallpapers/com.hasib.litewallpaper/"
cp -a "$LINUX_ROOT/plasma/package-plasma5/." \
  "$APPDIR/usr/share/lite-wallpaper/plasma5/com.hasib.litewallpaper/"
cp -a "$LINUX_ROOT/plasma/kwin-watcher/." \
  "$APPDIR/usr/share/kwin/scripts/com.hasib.litewallpaper.watcher/"

install -m 0644 "$LINUX_ROOT/assets/com.hasib.LiteWallpaper.desktop" \
  "$APPDIR/usr/share/applications/com.hasib.LiteWallpaper.desktop"
install -m 0644 "$LINUX_ROOT/assets/com.hasib.LiteWallpaper.desktop" \
  "$APPDIR/com.hasib.LiteWallpaper.desktop"
install -m 0644 "$LINUX_ROOT/assets/com.hasib.LiteWallpaper.metainfo.xml" \
  "$APPDIR/usr/share/metainfo/com.hasib.LiteWallpaper.metainfo.xml"

for size in 16x16 24x24 32x32 48x48 64x64 128x128 256x256 512x512; do
  src_icon="$LINUX_ROOT/assets/icons/hicolor/$size/apps/com.hasib.LiteWallpaper.png"
  if [[ -f "$src_icon" ]]; then
    install -d "$APPDIR/usr/share/icons/hicolor/$size/apps"
    install -m 0644 "$src_icon" "$APPDIR/usr/share/icons/hicolor/$size/apps/com.hasib.LiteWallpaper.png"
  fi
done
cp "$LINUX_ROOT/assets/icons/hicolor/256x256/apps/com.hasib.LiteWallpaper.png" \
  "$APPDIR/com.hasib.LiteWallpaper.png"
cp "$APPDIR/com.hasib.LiteWallpaper.png" "$APPDIR/.DirIcon"

cat >"$APPDIR/AppRun" <<'EOF'
#!/usr/bin/env bash
set -euo pipefail
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
export PATH="$HERE/usr/bin:${PATH:-}"
export QML_IMPORT_PATH="$HERE/usr/lib/qt6/qml${QML_IMPORT_PATH:+:$QML_IMPORT_PATH}"
export QML2_IMPORT_PATH="$HERE/usr/lib/qt6/qml${QML2_IMPORT_PATH:+:$QML2_IMPORT_PATH}"

case "${1:-}" in
  --install-kde-integration)
    PLASMA_VER="${KDE_SESSION_VERSION:-6}"
    SHARE_DIR="${XDG_DATA_HOME:-$HOME/.local/share}"
    QML_ROOT="$HOME/.local/lib/qt6/qml"
    mkdir -p "$SHARE_DIR/plasma/wallpapers/com.hasib.litewallpaper" \
             "$SHARE_DIR/kwin/scripts/com.hasib.litewallpaper.watcher" \
             "$QML_ROOT/com/hasib/litewallpaper" \
             "${XDG_CONFIG_HOME:-$HOME/.config}/plasma-workspace/env"
    if [[ "$PLASMA_VER" == "5" ]]; then
      cp -a "$HERE/usr/share/lite-wallpaper/plasma5/com.hasib.litewallpaper/." \
        "$SHARE_DIR/plasma/wallpapers/com.hasib.litewallpaper/"
    else
      cp -a "$HERE/usr/share/plasma/wallpapers/com.hasib.litewallpaper/." \
        "$SHARE_DIR/plasma/wallpapers/com.hasib.litewallpaper/"
    fi
    cp -a "$HERE/usr/share/kwin/scripts/com.hasib.litewallpaper.watcher/." \
      "$SHARE_DIR/kwin/scripts/com.hasib.litewallpaper.watcher/"
    install -m 0755 "$HERE/usr/lib/qt6/qml/com/hasib/litewallpaper/liblitewallqml.so" \
      "$QML_ROOT/com/hasib/litewallpaper/liblitewallqml.so"
    install -m 0644 "$HERE/usr/lib/qt6/qml/com/hasib/litewallpaper/qmldir" \
      "$QML_ROOT/com/hasib/litewallpaper/qmldir"
    cat >"${XDG_CONFIG_HOME:-$HOME/.config}/plasma-workspace/env/litewallpaper-qml.sh" <<ENVEOF
export QML_IMPORT_PATH="${QML_ROOT}\${QML_IMPORT_PATH:+:\$QML_IMPORT_PATH}"
export QML2_IMPORT_PATH="${QML_ROOT}\${QML2_IMPORT_PATH:+:\$QML2_IMPORT_PATH}"
ENVEOF
    chmod 0755 "${XDG_CONFIG_HOME:-$HOME/.config}/plasma-workspace/env/litewallpaper-qml.sh"
    echo "Installed Plasma $PLASMA_VER KPackage, KWin watcher, and QML plugin into ~/.local."
    exit 0
    ;;
  --runtime)
    shift
    exec "$HERE/usr/bin/litewallpaper-runtime" "$@"
    ;;
  *)
    exec "$HERE/usr/bin/litewallpaper" "$@"
    ;;
esac
EOF
chmod 0755 "$APPDIR/AppRun"

TOOL_BIN=""
if command -v appimagetool >/dev/null 2>&1; then
  TOOL_BIN="appimagetool"
else
  if [[ ! -x "$TOOL_CACHE" ]]; then
    URL="https://github.com/AppImage/appimagetool/releases/download/continuous/appimagetool-${APPIMAGE_ARCH}.AppImage"
    if command -v curl >/dev/null 2>&1; then
      curl -fsSL "$URL" -o "$TOOL_CACHE"
    elif command -v wget >/dev/null 2>&1; then
      wget -qO "$TOOL_CACHE" "$URL"
    else
      echo "Neither appimagetool nor curl/wget is available." >&2
      exit 1
    fi
    chmod +x "$TOOL_CACHE"
  fi
  TOOL_BIN="$TOOL_CACHE"
fi

APPIMAGE_PATH="$OUT_DIR/LiteWallpaper-${VERSION}-${APPIMAGE_ARCH}.AppImage"
if [[ "$TOOL_BIN" == *".AppImage" ]]; then
  ARCH="$APPIMAGE_ARCH" "$TOOL_BIN" --appimage-extract-and-run "$APPDIR" "$APPIMAGE_PATH"
else
  ARCH="$APPIMAGE_ARCH" "$TOOL_BIN" "$APPDIR" "$APPIMAGE_PATH"
fi
chmod 0755 "$APPIMAGE_PATH"
echo "Built AppImage: $APPIMAGE_PATH"
