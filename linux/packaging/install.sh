#!/usr/bin/env bash
set -euo pipefail

MODE="auto"
PREFIX=""
PLASMA_VERSION="auto"

usage() {
  cat <<'EOF'
Install Lite Wallpaper for KDE Plasma 6 / 5.

Usage: install.sh [OPTIONS]
  --user                    Install into ~/.local (default for non-root users)
  --system                  Install into /usr/local (default for root)
  --prefix DIR              Custom installation prefix (implies bin/ and share/ under DIR)
  --plasma-version <auto|6|5>
                            Choose Plasma wallpaper KPackage variant (default: auto)
  -h, --help                Show this help text
EOF
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --user) MODE="user"; shift ;;
    --system) MODE="system"; shift ;;
    --prefix) PREFIX="${2:-}"; shift 2 ;;
    --plasma-version) PLASMA_VERSION="${2:-auto}"; shift 2 ;;
    -h|--help) usage; exit 0 ;;
    *) echo "Unknown option: $1" >&2; usage >&2; exit 2 ;;
  esac
done

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

# Detect whether invoked from extracted release tarball or from repo linux/packaging/
if [[ -d "$SCRIPT_DIR/bin" && -d "$SCRIPT_DIR/assets" ]]; then
  STAGE_ROOT="$SCRIPT_DIR"
  SRC_BIN="${BIN_DIR_SRC:-$STAGE_ROOT/bin}"
  SRC_QML="${QML_DIR_SRC:-$STAGE_ROOT/qml/com/hasib/litewallpaper}"
  SRC_PLASMA6="$STAGE_ROOT/plasma/package-plasma6"
  SRC_PLASMA5="$STAGE_ROOT/plasma/package-plasma5"
  SRC_KWIN="$STAGE_ROOT/plasma/kwin-watcher"
  SRC_ASSETS="$STAGE_ROOT/assets"
else
  LINUX_ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"
  SRC_BIN="${BIN_DIR_SRC:-/tmp/litewall-linux-target/release}"
  SRC_QML="${QML_DIR_SRC:-/tmp/litewall-qml-build/qml/com/hasib/litewallpaper}"
  SRC_PLASMA6="$LINUX_ROOT/plasma/package-plasma6"
  SRC_PLASMA5="$LINUX_ROOT/plasma/package-plasma5"
  SRC_KWIN="$LINUX_ROOT/plasma/kwin-watcher"
  SRC_ASSETS="$LINUX_ROOT/assets"
fi

for f in litewallpaper litewallpaper-runtime litewallpaper-player; do
  if [[ ! -f "$SRC_BIN/$f" ]]; then
    echo "Missing binary: $SRC_BIN/$f" >&2
    exit 1
  fi
done
if [[ ! -f "$SRC_QML/liblitewallqml.so" || ! -f "$SRC_QML/qmldir" ]]; then
  echo "Missing Qt6 QML plugin in: $SRC_QML" >&2
  exit 1
fi

if [[ "$PLASMA_VERSION" == "auto" ]]; then
  if [[ "${KDE_SESSION_VERSION:-}" == "5" ]]; then
    PLASMA_VERSION="5"
  elif command -v plasmashell >/dev/null 2>&1; then
    VER_STR="$(plasmashell --version 2>/dev/null || true)"
    if [[ "$VER_STR" =~ ([0-9]+)\. ]]; then
      if [[ "${BASH_REMATCH[1]}" == "5" ]]; then
        PLASMA_VERSION="5"
      else
        PLASMA_VERSION="6"
      fi
    else
      PLASMA_VERSION="6"
    fi
  else
    PLASMA_VERSION="6"
  fi
fi

if [[ "$MODE" == "auto" ]]; then
  if [[ "$(id -u)" -eq 0 ]]; then
    MODE="system"
  else
    MODE="user"
  fi
fi

detect_system_qml_dir() {
  local base=""
  if command -v qtpaths6 >/dev/null 2>&1; then
    base="$(qtpaths6 --query QT_INSTALL_QML 2>/dev/null || true)"
  elif command -v qmake6 >/dev/null 2>&1; then
    base="$(qmake6 -query QT_INSTALL_QML 2>/dev/null || true)"
  elif command -v qmake-qt6 >/dev/null 2>&1; then
    base="$(qmake-qt6 -query QT_INSTALL_QML 2>/dev/null || true)"
  fi
  if [[ -n "$base" ]]; then
    echo "$base"
  elif [[ -d /usr/lib64/qt6/qml ]]; then
    echo "/usr/lib64/qt6/qml"
  elif [[ -d /usr/lib/aarch64-linux-gnu/qt6/qml ]]; then
    echo "/usr/lib/aarch64-linux-gnu/qt6/qml"
  elif [[ -d /usr/lib/x86_64-linux-gnu/qt6/qml ]]; then
    echo "/usr/lib/x86_64-linux-gnu/qt6/qml"
  else
    echo "/usr/lib/qt6/qml"
  fi
}

if [[ "$MODE" == "user" ]]; then
  USER_LOCAL_BASE="${PREFIX:-$HOME/.local}"
  BIN_DIR="$USER_LOCAL_BASE/bin"
  SHARE_DIR="${XDG_DATA_HOME:-$USER_LOCAL_BASE/share}"
  QML_ROOT="${QML_INSTALL_BASE:-$USER_LOCAL_BASE/lib/qt6/qml}"
else
  SYS_PREFIX="${PREFIX:-/usr/local}"
  BIN_DIR="$SYS_PREFIX/bin"
  SHARE_DIR="$SYS_PREFIX/share"
  if [[ -n "$PREFIX" ]]; then
    QML_ROOT="${QML_INSTALL_BASE:-$SYS_PREFIX/lib/qt6/qml}"
  else
    QML_ROOT="${QML_INSTALL_BASE:-$(detect_system_qml_dir)}"
  fi
fi

QML_PLUGIN_DIR="$QML_ROOT/com/hasib/litewallpaper"
PLASMA_PKG_DIR="$SHARE_DIR/plasma/wallpapers/com.hasib.litewallpaper"
KWIN_PKG_DIR="$SHARE_DIR/kwin/scripts/com.hasib.litewallpaper.watcher"

echo "Installing Lite Wallpaper ($MODE mode, Plasma $PLASMA_VERSION)"
echo "  Binaries: $BIN_DIR"
echo "  Data:     $SHARE_DIR"
echo "  Qt6 QML:  $QML_PLUGIN_DIR"

install -d "$BIN_DIR" "$QML_PLUGIN_DIR" \
  "$PLASMA_PKG_DIR" "$KWIN_PKG_DIR" \
  "$SHARE_DIR/applications" "$SHARE_DIR/metainfo"

for b in litewallpaper litewallpaper-runtime litewallpaper-player; do
  install -m 0755 "$SRC_BIN/$b" "$BIN_DIR/$b"
done

install -m 0755 "$SRC_QML/liblitewallqml.so" "$QML_PLUGIN_DIR/liblitewallqml.so"
install -m 0644 "$SRC_QML/qmldir" "$QML_PLUGIN_DIR/qmldir"

rm -rf "$PLASMA_PKG_DIR"
mkdir -p "$PLASMA_PKG_DIR"
if [[ "$PLASMA_VERSION" == "5" ]]; then
  cp -a "$SRC_PLASMA5/." "$PLASMA_PKG_DIR/"
else
  cp -a "$SRC_PLASMA6/." "$PLASMA_PKG_DIR/"
fi

rm -rf "$KWIN_PKG_DIR"
mkdir -p "$KWIN_PKG_DIR"
cp -a "$SRC_KWIN/." "$KWIN_PKG_DIR/"

install -m 0644 "$SRC_ASSETS/com.hasib.LiteWallpaper.desktop" \
  "$SHARE_DIR/applications/com.hasib.LiteWallpaper.desktop"
install -m 0644 "$SRC_ASSETS/com.hasib.LiteWallpaper.metainfo.xml" \
  "$SHARE_DIR/metainfo/com.hasib.LiteWallpaper.metainfo.xml"

for size in 16x16 24x24 32x32 48x48 64x64 128x128 256x256 512x512; do
  src_icon="$SRC_ASSETS/icons/hicolor/$size/apps/com.hasib.LiteWallpaper.png"
  if [[ -f "$src_icon" ]]; then
    install -d "$SHARE_DIR/icons/hicolor/$size/apps"
    install -m 0644 "$src_icon" "$SHARE_DIR/icons/hicolor/$size/apps/com.hasib.LiteWallpaper.png"
  fi
done

if [[ "$MODE" == "user" ]]; then
  ENV_DIR="${XDG_CONFIG_HOME:-$HOME/.config}/plasma-workspace/env"
  mkdir -p "$ENV_DIR"
  cat >"$ENV_DIR/litewallpaper-qml.sh" <<EOF
# Added by Lite Wallpaper installer so plasmashell resolves user Qt6/QML plugins
export QML_IMPORT_PATH="${QML_ROOT}\${QML_IMPORT_PATH:+:\$QML_IMPORT_PATH}"
export QML2_IMPORT_PATH="${QML_ROOT}\${QML2_IMPORT_PATH:+:\$QML2_IMPORT_PATH}"
EOF
  chmod 0755 "$ENV_DIR/litewallpaper-qml.sh"
fi

if command -v update-desktop-database >/dev/null 2>&1; then
  update-desktop-database "$SHARE_DIR/applications" >/dev/null 2>&1 || true
fi
if command -v gtk-update-icon-cache >/dev/null 2>&1; then
  gtk-update-icon-cache -f -t "$SHARE_DIR/icons/hicolor" >/dev/null 2>&1 || true
fi

echo "Lite Wallpaper installed cleanly."
echo "Note: For --user installs on Plasma, log out and log back in (or restart plasmashell) once so QML_IMPORT_PATH takes effect."
