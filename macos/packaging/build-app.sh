#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
MACOS_DIR="$(cd "$SCRIPT_DIR/.." && pwd)"
ROOT_DIR="$(cd "$MACOS_DIR/.." && pwd)"

VERSION="${LITEWALL_VERSION:-4.1.0}"
ARCH="$(uname -m)"
if [[ "$ARCH" == "arm64" ]]; then
    TARGET_TRIPLE="aarch64-apple-darwin"
else
    TARGET_TRIPLE="x86_64-apple-darwin"
fi

if [[ -d "/Library/Developer/CommandLineTools" && -z "${DEVELOPER_DIR:-}" ]]; then
    export DEVELOPER_DIR="/Library/Developer/CommandLineTools"
fi

if [[ -z "${LITEWALL_COMMIT:-}" ]]; then
    if [[ -d "$ROOT_DIR/.git" ]] && command -v git >/dev/null 2>&1; then
        LITEWALL_COMMIT="$(git -C "$ROOT_DIR" rev-parse HEAD 2>/dev/null || true)"
    fi
    if [[ -z "${LITEWALL_COMMIT:-}" ]]; then
        LITEWALL_COMMIT="0000000000000000000000000000000000000000"
    fi
    export LITEWALL_COMMIT
fi

echo "==> Building Release macOS workspace ($ARCH)..."
cd "$MACOS_DIR"
cargo build --offline --release --workspace

BIN_DIR="$MACOS_DIR/target/release"
DIST_DIR="$MACOS_DIR/dist"
APP_DIR="$DIST_DIR/LiteWallpaper.app"
CONTENTS="$APP_DIR/Contents"
MACOS_BIN_DIR="$CONTENTS/MacOS"
HELPERS_DIR="$CONTENTS/Helpers"
RES_DIR="$CONTENTS/Resources"

rm -rf "$APP_DIR"
mkdir -p "$MACOS_BIN_DIR" "$HELPERS_DIR" "$RES_DIR"

cp "$BIN_DIR/LiteWallpaper" "$MACOS_BIN_DIR/LiteWallpaper"
cp "$BIN_DIR/LiteWallpaperRuntime" "$HELPERS_DIR/LiteWallpaperRuntime"
chmod +x "$MACOS_BIN_DIR/LiteWallpaper" "$HELPERS_DIR/LiteWallpaperRuntime"

cp "$ROOT_DIR/assets/branding.png" "$RES_DIR/branding.png"

# Generate AppIcon.icns from branding.png using iconutil or direct sips conversion
ICONSET="$DIST_DIR/AppIcon.iconset"
rm -rf "$ICONSET"
mkdir -p "$ICONSET"
SRC_PNG="$ROOT_DIR/assets/branding.png"
sips -z 16 16     "$SRC_PNG" --out "$ICONSET/icon_16x16.png"      >/dev/null
sips -z 32 32     "$SRC_PNG" --out "$ICONSET/icon_16x16@2x.png"   >/dev/null
sips -z 32 32     "$SRC_PNG" --out "$ICONSET/icon_32x32.png"      >/dev/null
sips -z 64 64     "$SRC_PNG" --out "$ICONSET/icon_32x32@2x.png"   >/dev/null
sips -z 128 128   "$SRC_PNG" --out "$ICONSET/icon_128x128.png"    >/dev/null
sips -z 256 256   "$SRC_PNG" --out "$ICONSET/icon_128x128@2x.png" >/dev/null
sips -z 256 256   "$SRC_PNG" --out "$ICONSET/icon_256x256.png"    >/dev/null
sips -z 512 512   "$SRC_PNG" --out "$ICONSET/icon_256x256@2x.png" >/dev/null
sips -z 512 512   "$SRC_PNG" --out "$ICONSET/icon_512x512.png"    >/dev/null
sips -z 1024 1024 "$SRC_PNG" --out "$ICONSET/icon_512x512@2x.png" >/dev/null
if ! iconutil -c icns "$ICONSET" -o "$RES_DIR/AppIcon.icns" 2>/dev/null; then
    sips -s format icns "$SRC_PNG" --out "$RES_DIR/AppIcon.icns" >/dev/null
fi
rm -rf "$ICONSET"

cat > "$CONTENTS/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleDevelopmentRegion</key>
    <string>en</string>
    <key>CFBundleDisplayName</key>
    <string>Lite Wallpaper</string>
    <key>CFBundleExecutable</key>
    <string>LiteWallpaper</string>
    <key>CFBundleIconFile</key>
    <string>AppIcon</string>
    <key>CFBundleIdentifier</key>
    <string>com.hasib.LiteWallpaper</string>
    <key>CFBundleInfoDictionaryVersion</key>
    <string>6.0</string>
    <key>CFBundleName</key>
    <string>Lite Wallpaper</string>
    <key>CFBundlePackageType</key>
    <string>APPL</string>
    <key>CFBundleShortVersionString</key>
    <string>${VERSION}</string>
    <key>CFBundleVersion</key>
    <string>${VERSION}</string>
    <key>LSMinimumSystemVersion</key>
    <string>13.0</string>
    <key>NSHighResolutionCapable</key>
    <true/>
    <key>NSPrincipalClass</key>
    <string>NSApplication</string>
    <key>LSApplicationCategoryType</key>
    <string>public.app-category.utilities</string>
    <key>LSEnvironment</key>
    <dict>
        <key>MallocSpaceEfficient</key>
        <string>1</string>
    </dict>
    <key>CFBundleDocumentTypes</key>
    <array>
        <dict>
            <key>CFBundleTypeName</key>
            <string>Media File</string>
            <key>CFBundleTypeRole</key>
            <string>Viewer</string>
            <key>LSItemContentTypes</key>
            <array>
                <string>public.movie</string>
                <string>public.image</string>
                <string>com.compuserve.gif</string>
            </array>
        </dict>
    </array>
</dict>
</plist>
EOF

echo "==> Ad-hoc signing LiteWallpaper.app..."
codesign --force --sign - "$HELPERS_DIR/LiteWallpaperRuntime"
codesign --force --deep --sign - "$APP_DIR"
codesign --verify --deep --strict "$APP_DIR"

TAR_NAME="LiteWallpaper-${VERSION}-macos-${ARCH}.tar.gz"
DMG_NAME="LiteWallpaper-${VERSION}-macos-${ARCH}.dmg"
DMG_STAGE="$DIST_DIR/dmg-stage"

rm -f "$DIST_DIR/$TAR_NAME" "$DIST_DIR/$DMG_NAME" "$DIST_DIR/SHA256SUMS.txt"
tar -C "$DIST_DIR" -czf "$DIST_DIR/$TAR_NAME" LiteWallpaper.app

echo "==> Creating macOS Disk Image ($DMG_NAME)..."
rm -rf "$DMG_STAGE"
mkdir -p "$DMG_STAGE"
ditto "$APP_DIR" "$DMG_STAGE/LiteWallpaper.app"
ln -s /Applications "$DMG_STAGE/Applications"

hdiutil create \
    -volname "Lite Wallpaper ${VERSION}" \
    -srcfolder "$DMG_STAGE" \
    -ov \
    -format UDZO \
    -imagekey zlib-level=9 \
    "$DIST_DIR/$DMG_NAME" >/dev/null
rm -rf "$DMG_STAGE"

hdiutil verify "$DIST_DIR/$DMG_NAME" >/dev/null

(
    cd "$DIST_DIR"
    shasum -a 256 "$DMG_NAME" "$TAR_NAME" > SHA256SUMS.txt
)

echo "==> Built App : $APP_DIR"
echo "==> Built DMG : $DIST_DIR/$DMG_NAME"
echo "==> Archive   : $DIST_DIR/$TAR_NAME"
echo "==> Checksums : $DIST_DIR/SHA256SUMS.txt"
cat "$DIST_DIR/SHA256SUMS.txt"
du -sh "$APP_DIR" "$DIST_DIR/$DMG_NAME" "$DIST_DIR/$TAR_NAME"
