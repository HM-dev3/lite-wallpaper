#!/usr/bin/env bash
set -euo pipefail

VERSION="${VERSION:-2.1.0}"
ARCH="${ARCH:-$(dpkg --print-architecture 2>/dev/null || echo amd64)}"
if [[ -z "${MULTIARCH:-}" ]]; then
  if command -v dpkg-architecture >/dev/null 2>&1; then
    MULTIARCH="$(dpkg-architecture -qDEB_HOST_MULTIARCH 2>/dev/null || true)"
  fi
  if [[ -z "${MULTIARCH:-}" ]]; then
    case "$ARCH" in
      arm64) MULTIARCH="aarch64-linux-gnu" ;;
      armhf) MULTIARCH="arm-linux-gnueabihf" ;;
      *)     MULTIARCH="x86_64-linux-gnu" ;;
    esac
  fi
fi
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
LINUX_ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"
BIN_DIR="${BIN_DIR:-/tmp/litewall-linux-target/release}"
QML_DIR="${QML_DIR:-/tmp/litewall-qml-build/qml/com/hasib/litewallpaper}"
OUT_DIR="${OUT_DIR:-$LINUX_ROOT/dist}"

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

PKG_DIR="$STAGE_PARENT/lite-wallpaper_${VERSION}_${ARCH}"
mkdir -p \
  "$PKG_DIR/DEBIAN" \
  "$PKG_DIR/usr/bin" \
  "$PKG_DIR/usr/lib/${MULTIARCH}/qt6/qml/com/hasib/litewallpaper" \
  "$PKG_DIR/usr/share/plasma/wallpapers/com.hasib.litewallpaper" \
  "$PKG_DIR/usr/share/lite-wallpaper/plasma5/com.hasib.litewallpaper" \
  "$PKG_DIR/usr/share/kwin/scripts/com.hasib.litewallpaper.watcher" \
  "$PKG_DIR/usr/share/applications" \
  "$PKG_DIR/usr/share/metainfo" \
  "$OUT_DIR"

for f in litewallpaper litewallpaper-runtime litewallpaper-player; do
  install -m 0755 "$BIN_DIR/$f" "$PKG_DIR/usr/bin/$f"
  if command -v strip >/dev/null 2>&1; then
    strip --strip-unneeded "$PKG_DIR/usr/bin/$f" || true
  fi
done

install -m 0755 "$QML_DIR/liblitewallqml.so" \
  "$PKG_DIR/usr/lib/${MULTIARCH}/qt6/qml/com/hasib/litewallpaper/liblitewallqml.so"
if command -v strip >/dev/null 2>&1; then
  strip --strip-unneeded \
    "$PKG_DIR/usr/lib/${MULTIARCH}/qt6/qml/com/hasib/litewallpaper/liblitewallqml.so" || true
fi
tr -d '\r' <"$QML_DIR/qmldir" \
  >"$PKG_DIR/usr/lib/${MULTIARCH}/qt6/qml/com/hasib/litewallpaper/qmldir"
chmod 0644 "$PKG_DIR/usr/lib/${MULTIARCH}/qt6/qml/com/hasib/litewallpaper/qmldir"

cp -a "$LINUX_ROOT/plasma/package-plasma6/." \
  "$PKG_DIR/usr/share/plasma/wallpapers/com.hasib.litewallpaper/"
cp -a "$LINUX_ROOT/plasma/package-plasma5/." \
  "$PKG_DIR/usr/share/lite-wallpaper/plasma5/com.hasib.litewallpaper/"
cp -a "$LINUX_ROOT/plasma/kwin-watcher/." \
  "$PKG_DIR/usr/share/kwin/scripts/com.hasib.litewallpaper.watcher/"

install -m 0644 "$LINUX_ROOT/assets/com.hasib.LiteWallpaper.desktop" \
  "$PKG_DIR/usr/share/applications/com.hasib.LiteWallpaper.desktop"
install -m 0644 "$LINUX_ROOT/assets/com.hasib.LiteWallpaper.metainfo.xml" \
  "$PKG_DIR/usr/share/metainfo/com.hasib.LiteWallpaper.metainfo.xml"

for size in 16x16 24x24 32x32 48x48 64x64 128x128 256x256 512x512; do
  src_icon="$LINUX_ROOT/assets/icons/hicolor/$size/apps/com.hasib.LiteWallpaper.png"
  if [[ -f "$src_icon" ]]; then
    install -d "$PKG_DIR/usr/share/icons/hicolor/$size/apps"
    install -m 0644 "$src_icon" "$PKG_DIR/usr/share/icons/hicolor/$size/apps/com.hasib.LiteWallpaper.png"
  fi
done

INSTALLED_SIZE="$(du -sk "$PKG_DIR/usr" | awk '{print $1}')"

cat >"$PKG_DIR/DEBIAN/control" <<EOF
Package: lite-wallpaper
Version: ${VERSION}
Section: video
Priority: optional
Architecture: ${ARCH}
Maintainer: Hasib <contact@hasibm.com>
Homepage: https://github.com/HM-dev3/lite-wallpaper
Installed-Size: ${INSTALLED_SIZE}
Depends: libc6 (>= 2.34), libmpv2 | libmpv1, libqt6quick6, libqt6qml6, libqt6opengl6, libqt6gui6, libqt6core6t64 | libqt6core6, libqt6dbus6
Recommends: plasma-workspace, kwin-wayland | kwin-x11, ffmpeg, kdialog | zenity, mpv
Description: Native pure-Rust live wallpaper studio and engine for KDE Plasma
 Lite Wallpaper renders hardware-accelerated videos, animated GIFs, and
 static images natively behind KDE Plasma icons via a lightweight Qt6 +
 libmpv wallpaper plugin, coupled with a sub-5 MB background policy engine
 and a Pure Monochrome Sunlit studio UI that exits to 0 MB when closed.
EOF
chmod 0644 "$PKG_DIR/DEBIAN/control"

cat >"$PKG_DIR/DEBIAN/postinst" <<'EOF'
#!/bin/sh
set -e
if command -v update-desktop-database >/dev/null 2>&1; then
  update-desktop-database /usr/share/applications >/dev/null 2>&1 || true
fi
if command -v gtk-update-icon-cache >/dev/null 2>&1; then
  gtk-update-icon-cache -f -t /usr/share/icons/hicolor >/dev/null 2>&1 || true
fi
exit 0
EOF

cat >"$PKG_DIR/DEBIAN/postrm" <<'EOF'
#!/bin/sh
set -e
if command -v update-desktop-database >/dev/null 2>&1; then
  update-desktop-database /usr/share/applications >/dev/null 2>&1 || true
fi
if command -v gtk-update-icon-cache >/dev/null 2>&1; then
  gtk-update-icon-cache -f -t /usr/share/icons/hicolor >/dev/null 2>&1 || true
fi
exit 0
EOF
chmod 0755 "$PKG_DIR/DEBIAN/postinst" "$PKG_DIR/DEBIAN/postrm"

DEB_PATH="$OUT_DIR/lite-wallpaper_${VERSION}_${ARCH}.deb"
if ! dpkg-deb --build --root-owner-group "$PKG_DIR" "$DEB_PATH" 2>/dev/null; then
  if command -v fakeroot >/dev/null 2>&1; then
    fakeroot dpkg-deb --build "$PKG_DIR" "$DEB_PATH"
  else
    dpkg-deb --build "$PKG_DIR" "$DEB_PATH"
  fi
fi
echo "Built Debian package: $DEB_PATH"
