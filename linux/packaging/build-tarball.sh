#!/usr/bin/env bash
set -euo pipefail

VERSION="${VERSION:-2.1.0}"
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

UNAME_ARCH="${UNAME_ARCH:-$(uname -m)}"
PKG_NAME="LiteWallpaper-${VERSION}-linux-${UNAME_ARCH}"
STAGE="$STAGE_PARENT/$PKG_NAME"

mkdir -p \
  "$STAGE/bin" \
  "$STAGE/qml/com/hasib/litewallpaper" \
  "$STAGE/plasma" \
  "$STAGE/assets" \
  "$OUT_DIR"

for f in litewallpaper litewallpaper-runtime litewallpaper-player; do
  cp "$BIN_DIR/$f" "$STAGE/bin/$f"
  chmod 0755 "$STAGE/bin/$f"
  if command -v strip >/dev/null 2>&1; then
    strip --strip-unneeded "$STAGE/bin/$f" || true
  fi
done

cp "$QML_DIR/liblitewallqml.so" "$STAGE/qml/com/hasib/litewallpaper/liblitewallqml.so"
chmod 0755 "$STAGE/qml/com/hasib/litewallpaper/liblitewallqml.so"
if command -v strip >/dev/null 2>&1; then
  strip --strip-unneeded "$STAGE/qml/com/hasib/litewallpaper/liblitewallqml.so" || true
fi
tr -d '\r' <"$QML_DIR/qmldir" >"$STAGE/qml/com/hasib/litewallpaper/qmldir"
chmod 0644 "$STAGE/qml/com/hasib/litewallpaper/qmldir"

cp -a "$LINUX_ROOT/plasma/package-plasma6" "$STAGE/plasma/"
cp -a "$LINUX_ROOT/plasma/package-plasma5" "$STAGE/plasma/"
cp -a "$LINUX_ROOT/plasma/kwin-watcher" "$STAGE/plasma/"
cp -a "$LINUX_ROOT/assets/." "$STAGE/assets/"

tr -d '\r' <"$SCRIPT_DIR/install.sh" >"$STAGE/install.sh"
tr -d '\r' <"$SCRIPT_DIR/uninstall.sh" >"$STAGE/uninstall.sh"
chmod 0755 "$STAGE/install.sh" "$STAGE/uninstall.sh"

if [[ -f "$LINUX_ROOT/README.md" ]]; then
  cp "$LINUX_ROOT/README.md" "$STAGE/README.md"
fi

ARCHIVE="$OUT_DIR/${PKG_NAME}.tar.gz"
tar -C "$STAGE_PARENT" -czf "$ARCHIVE" "$PKG_NAME"
echo "Built portable tarball: $ARCHIVE"
