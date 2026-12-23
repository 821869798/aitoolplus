#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

VERSION="${1:-}"
VERSION="${VERSION#v}"
if [[ ! "$VERSION" =~ ^[0-9] ]]; then
  VERSION="$(awk -F'"' '/^version = "/ { print $2; exit }' Cargo.toml)"
fi

BIN_PATH="${2:-}"
if [[ -z "$BIN_PATH" ]]; then
  if [[ -f "target/aarch64-apple-darwin/release/aitoolplus" ]]; then
    BIN_PATH="target/aarch64-apple-darwin/release/aitoolplus"
  else
    BIN_PATH="target/release/aitoolplus"
  fi
fi

if [[ ! -f "$BIN_PATH" ]]; then
  echo "Error: compiled binary not found at $BIN_PATH" >&2
  exit 1
fi

DIST_DIR="target/dist"
APP_NAME="AIToolPlus.app"
APP_DIR="$DIST_DIR/$APP_NAME"
DMG_NAME="aitoolplus-macos-arm64.dmg"
DMG_PATH="$DIST_DIR/$DMG_NAME"
WORK_DIR="$(mktemp -d)"
trap 'rm -rf "$WORK_DIR"' EXIT

mkdir -p "$DIST_DIR"
rm -rf "$APP_DIR" "$DMG_PATH" "$DMG_PATH.sha256"

echo "Building macOS app bundle for v$VERSION from $BIN_PATH..."

mkdir -p "$APP_DIR/Contents/MacOS" "$APP_DIR/Contents/Resources"
cp "$BIN_PATH" "$APP_DIR/Contents/MacOS/aitoolplus"
chmod 755 "$APP_DIR/Contents/MacOS/aitoolplus"

sed "s/__VERSION__/$VERSION/g" tools/macos/Info.plist > "$APP_DIR/Contents/Info.plist"

# Build AppIcon.icns from 1024x1024 source PNG using macOS sips + iconutil
ICON_SRC="assets/aitoolplus_icon_full.png"
if [[ ! -f "$ICON_SRC" ]]; then
  ICON_SRC="assets/aitoolplus_icon.png"
fi
ICONSET_DIR="$WORK_DIR/AppIcon.iconset"
mkdir -p "$ICONSET_DIR"

sips -s format png -z 16 16     "$ICON_SRC" --out "$ICONSET_DIR/icon_16x16.png"      >/dev/null
sips -s format png -z 32 32     "$ICON_SRC" --out "$ICONSET_DIR/icon_16x16@2x.png"   >/dev/null
sips -s format png -z 32 32     "$ICON_SRC" --out "$ICONSET_DIR/icon_32x32.png"      >/dev/null
sips -s format png -z 64 64     "$ICON_SRC" --out "$ICONSET_DIR/icon_32x32@2x.png"   >/dev/null
sips -s format png -z 128 128   "$ICON_SRC" --out "$ICONSET_DIR/icon_128x128.png"    >/dev/null
sips -s format png -z 256 256   "$ICON_SRC" --out "$ICONSET_DIR/icon_128x128@2x.png" >/dev/null
sips -s format png -z 256 256   "$ICON_SRC" --out "$ICONSET_DIR/icon_256x256.png"    >/dev/null
sips -s format png -z 512 512   "$ICON_SRC" --out "$ICONSET_DIR/icon_256x256@2x.png" >/dev/null
sips -s format png -z 512 512   "$ICON_SRC" --out "$ICONSET_DIR/icon_512x512.png"    >/dev/null
sips -s format png -z 1024 1024 "$ICON_SRC" --out "$ICONSET_DIR/icon_512x512@2x.png" >/dev/null
iconutil -c icns "$ICONSET_DIR" -o "$APP_DIR/Contents/Resources/AppIcon.icns"

# Clean extended attributes and sign (ad-hoc by default; Developer ID if configured)
xattr -cr "$APP_DIR"
if [[ -n "${APPLE_SIGNING_IDENTITY:-}" ]]; then
  codesign --force --deep --options runtime --timestamp --sign "$APPLE_SIGNING_IDENTITY" "$APP_DIR"
else
  codesign --force --deep --sign - "$APP_DIR"
fi

# Package signed .app.tar.gz for atomic nsh-updater in-app replacement
NSH_TAR_NAME="aitoolplus-macos-arm64.app.tar.gz"
NSH_TAR_PATH="$DIST_DIR/$NSH_TAR_NAME"
rm -f "$NSH_TAR_PATH" "$NSH_TAR_PATH.sha256"
COPYFILE_DISABLE=1 tar -czf "$NSH_TAR_PATH" -C "$DIST_DIR" "$APP_NAME"
shasum -a 256 "$NSH_TAR_PATH" | awk '{print tolower($1)}' > "$NSH_TAR_PATH.sha256"
echo "Packaged $NSH_TAR_PATH (sha256: $(cat "$NSH_TAR_PATH.sha256"))"

# Package drag-and-drop DMG via deterministic hdiutil
DMG_STAGE="$WORK_DIR/dmg-staging"
mkdir -p "$DMG_STAGE"
cp -R "$APP_DIR" "$DMG_STAGE/"
ln -s /Applications "$DMG_STAGE/Applications"

dmg_ok=0
for attempt in 1 2 3 4 5; do
  if [[ -d "/Volumes/AI ToolPlus" ]]; then
    hdiutil detach "/Volumes/AI ToolPlus" -force >/dev/null 2>&1 || true
  fi
  rm -f "$DMG_PATH"
  if hdiutil create \
    -volname "AI ToolPlus" \
    -srcfolder "$DMG_STAGE" \
    -ov \
    -format ULMO \
    "$DMG_PATH"; then
    dmg_ok=1
    break
  fi
  echo "hdiutil create failed on attempt $attempt/5; retrying in 3s..." >&2
  sleep 3
done

if [[ "$dmg_ok" -ne 1 ]]; then
  echo "Error: hdiutil create failed after 5 attempts" >&2
  exit 1
fi

shasum -a 256 "$DMG_PATH" | awk '{print tolower($1)}' > "$DMG_PATH.sha256"
echo "Packaged $DMG_PATH (sha256: $(cat "$DMG_PATH.sha256"))"
