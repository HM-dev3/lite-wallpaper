#!/usr/bin/env bash
set -euo pipefail

MODE="auto"
PREFIX=""
PURGE=0

usage() {
  cat <<'EOF'
Uninstall Lite Wallpaper.

Usage: uninstall.sh [OPTIONS]
  --user        Remove user installation from ~/.local (default for non-root)
  --system      Remove system installation from /usr/local (default for root)
  --prefix DIR  Custom installation prefix used during install
  --purge       Also delete user settings, library, cache, and autostart entry
  -h, --help    Show this help text
EOF
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --user) MODE="user"; shift ;;
    --system) MODE="system"; shift ;;
    --prefix) PREFIX="${2:-}"; shift 2 ;;
    --purge) PURGE=1; shift ;;
    -h|--help) usage; exit 0 ;;
    *) echo "Unknown option: $1" >&2; usage >&2; exit 2 ;;
  esac
done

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
  BASE="${PREFIX:-$HOME/.local}"
  BIN_DIR="$BASE/bin"
  SHARE_DIR="${XDG_DATA_HOME:-$BASE/share}"
  QML_DIRS=("${QML_INSTALL_BASE:-$BASE/lib/qt6/qml}/com/hasib/litewallpaper")
else
  SYS_PREFIX="${PREFIX:-/usr/local}"
  BIN_DIR="$SYS_PREFIX/bin"
  SHARE_DIR="$SYS_PREFIX/share"
  QML_DIRS=(
    "${QML_INSTALL_BASE:-$SYS_PREFIX/lib/qt6/qml}/com/hasib/litewallpaper"
    "$(detect_system_qml_dir)/com/hasib/litewallpaper"
  )
fi

if [[ -x "$BIN_DIR/litewallpaper-runtime" ]]; then
  "$BIN_DIR/litewallpaper-runtime" --restore >/dev/null 2>&1 || true
fi

rm -f "$BIN_DIR/litewallpaper" "$BIN_DIR/litewallpaper-runtime" "$BIN_DIR/litewallpaper-player"
for qdir in "${QML_DIRS[@]}"; do
  rm -rf "$qdir"
  rmdir "$(dirname "$qdir")" 2>/dev/null || true
done

rm -rf "$SHARE_DIR/plasma/wallpapers/com.hasib.litewallpaper"
rm -rf "$SHARE_DIR/kwin/scripts/com.hasib.litewallpaper.watcher"
rm -f "$SHARE_DIR/applications/com.hasib.LiteWallpaper.desktop"
rm -f "$SHARE_DIR/metainfo/com.hasib.LiteWallpaper.metainfo.xml"

for size in 16x16 24x24 32x32 48x48 64x64 128x128 256x256 512x512; do
  rm -f "$SHARE_DIR/icons/hicolor/$size/apps/com.hasib.LiteWallpaper.png"
done

if [[ "$MODE" == "user" ]]; then
  rm -f "${XDG_CONFIG_HOME:-$HOME/.config}/plasma-workspace/env/litewallpaper-qml.sh"
fi

if [[ "$PURGE" -eq 1 ]]; then
  rm -rf \
    "${XDG_CONFIG_HOME:-$HOME/.config}/lite-wallpaper" \
    "${XDG_DATA_HOME:-$HOME/.local/share}/lite-wallpaper" \
    "${XDG_CACHE_HOME:-$HOME/.cache}/lite-wallpaper" \
    "${XDG_RUNTIME_DIR:-/tmp}/lite-wallpaper"
  rm -f "${XDG_CONFIG_HOME:-$HOME/.config}/autostart/com.hasib.LiteWallpaper.desktop"
fi

if command -v update-desktop-database >/dev/null 2>&1; then
  update-desktop-database "$SHARE_DIR/applications" >/dev/null 2>&1 || true
fi
if command -v gtk-update-icon-cache >/dev/null 2>&1; then
  gtk-update-icon-cache -f -t "$SHARE_DIR/icons/hicolor" >/dev/null 2>&1 || true
fi

echo "Lite Wallpaper uninstalled ($MODE mode)."
