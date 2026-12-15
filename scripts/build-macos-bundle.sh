#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"

TARGET=""
OUTPUT_DIR=""

usage() {
  cat <<'EOF'
Usage: scripts/build-macos-bundle.sh [--target <aarch64-apple-darwin|x86_64-apple-darwin>] [--output-dir <dir>] [<target>]
EOF
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --target)
      if [[ $# -lt 2 ]]; then
        echo "Error: --target requires a value" >&2
        exit 1
      fi
      TARGET="$2"
      shift 2
      ;;
    --output-dir)
      if [[ $# -lt 2 ]]; then
        echo "Error: --output-dir requires a value" >&2
        exit 1
      fi
      OUTPUT_DIR="$2"
      shift 2
      ;;
    -h|--help)
      usage
      exit 0
      ;;
    -*)
      echo "Error: unknown option: $1" >&2
      usage >&2
      exit 1
      ;;
    *)
      if [[ -n "$TARGET" ]]; then
        echo "Error: unexpected extra argument: $1" >&2
        usage >&2
        exit 1
      fi
      TARGET="$1"
      shift
      ;;
  esac
done

if [[ -z "$TARGET" ]]; then
  case "$(uname -m)" in
    arm64|aarch64)
      TARGET="aarch64-apple-darwin"
      ;;
    x86_64)
      TARGET="x86_64-apple-darwin"
      ;;
    *)
      echo "Error: unsupported host architecture: $(uname -m)" >&2
      exit 1
      ;;
  esac
fi

case "$TARGET" in
  aarch64-apple-darwin)
    ARCH="arm64"
    ;;
  x86_64-apple-darwin)
    ARCH="x86_64"
    ;;
  *)
    echo "Error: unsupported macOS target: $TARGET" >&2
    exit 1
    ;;
esac

cd "$REPO_ROOT"

METADATA_JSON="$(cargo metadata --locked --no-deps --format-version 1)"
VERSION="$(printf '%s' "$METADATA_JSON" | python3 -c '
import json, sys
data = json.load(sys.stdin)
pkgs = [p["version"] for p in data["packages"] if p["name"] == "korvexor-gateway-desktop"]
if len(pkgs) != 1 or not pkgs[0]:
    raise SystemExit("Unable to determine korvexor-gateway-desktop version from Cargo metadata")
print(pkgs[0])
')"
CARGO_TARGET_DIR_RESOLVED="$(printf '%s' "$METADATA_JSON" | python3 -c 'import json, sys; print(json.load(sys.stdin)["target_directory"])')"

cargo build --locked --release --features live --target "$TARGET"

BINARY_SRC="$CARGO_TARGET_DIR_RESOLVED/$TARGET/release/korvexor-gateway-desktop"
ICON_SRC="$REPO_ROOT/icons/gateway-logo.icns"

if [[ ! -f "$BINARY_SRC" ]]; then
  echo "Error: built binary not found at $BINARY_SRC" >&2
  exit 1
fi
if [[ ! -f "$ICON_SRC" ]]; then
  echo "Error: application icon not found at $ICON_SRC" >&2
  exit 1
fi

if [[ -n "$OUTPUT_DIR" ]]; then
  BUNDLE_DIR="$OUTPUT_DIR"
else
  BUNDLE_DIR="$CARGO_TARGET_DIR_RESOLVED/$TARGET/release/bundle"
fi

MACOS_DIR="$BUNDLE_DIR/macos"
DMG_DIR="$BUNDLE_DIR/dmg"
APP_BUNDLE="$MACOS_DIR/Korvexor Gateway.app"

rm -rf "$APP_BUNDLE"
mkdir -p "$APP_BUNDLE/Contents/MacOS" "$APP_BUNDLE/Contents/Resources" "$DMG_DIR"

cp "$BINARY_SRC" "$APP_BUNDLE/Contents/MacOS/korvexor-gateway-desktop"
chmod 0755 "$APP_BUNDLE/Contents/MacOS/korvexor-gateway-desktop"
cp "$ICON_SRC" "$APP_BUNDLE/Contents/Resources/gateway-logo.icns"

cat > "$APP_BUNDLE/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleName</key>
    <string>Korvexor Gateway</string>
    <key>CFBundleDisplayName</key>
    <string>Korvexor Gateway</string>
    <key>CFBundleIdentifier</key>
    <string>com.korvexor.gateway-desktop</string>
    <key>CFBundleExecutable</key>
    <string>korvexor-gateway-desktop</string>
    <key>CFBundleShortVersionString</key>
    <string>${VERSION}</string>
    <key>CFBundleVersion</key>
    <string>${VERSION}</string>
    <key>CFBundlePackageType</key>
    <string>APPL</string>
    <key>CFBundleIconFile</key>
    <string>gateway-logo.icns</string>
    <key>LSMinimumSystemVersion</key>
    <string>14.0</string>
    <key>NSHighResolutionCapable</key>
    <true/>
</dict>
</plist>
EOF

codesign --force --deep --sign "${APPLE_SIGNING_IDENTITY:--}" "$APP_BUNDLE"

ARCHIVE_PATH="$MACOS_DIR/korvexor-gateway-desktop-${VERSION}-macos-${ARCH}.app.tar.gz"
rm -f "$ARCHIVE_PATH"
COPYFILE_DISABLE=1 tar -C "$MACOS_DIR" -czf "$ARCHIVE_PATH" "Korvexor Gateway.app"

DMG_PATH="$DMG_DIR/korvexor-gateway-desktop-${VERSION}-macos-${ARCH}.dmg"
rm -f "$DMG_PATH"
DMG_STAGING="$(mktemp -d)"
trap 'rm -rf "$DMG_STAGING"' EXIT
ditto "$APP_BUNDLE" "$DMG_STAGING/Korvexor Gateway.app"
ln -s /Applications "$DMG_STAGING/Applications"

hdiutil create \
  -volname "Korvexor Gateway" \
  -srcfolder "$DMG_STAGING" \
  -ov \
  -format UDZO \
  "$DMG_PATH"

echo "Built app bundle: $APP_BUNDLE"
echo "Built updater archive: $ARCHIVE_PATH"
echo "Built DMG: $DMG_PATH"
