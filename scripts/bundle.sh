#!/bin/zsh
# Builds "Live Audio Rack.app" (menu bar app) into dist/.
#   --install      also copy it to ~/Applications
#   UNIVERSAL=1    build one binary for Apple Silicon and Intel
#   SIGN_IDENTITY  a "Developer ID Application: ..." identity; empty = ad hoc signing
set -euo pipefail
cd "$(dirname "$0")/.."

BINS=(live-audio-menubar live-audio)
if [[ "${UNIVERSAL:-}" == 1 ]]; then
  for t in aarch64-apple-darwin x86_64-apple-darwin; do
    MACOSX_DEPLOYMENT_TARGET=13.0 cargo build --release --target $t
  done
  mkdir -p target/universal
  for b in $BINS; do
    lipo -create -output target/universal/$b target/aarch64-apple-darwin/release/$b target/x86_64-apple-darwin/release/$b
  done
  BIN_DIR=target/universal
else
  cargo build --release
  BIN_DIR=target/release
fi

APP="dist/Live Audio Rack.app"
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
for b in $BINS; do cp "$BIN_DIR/$b" "$APP/Contents/MacOS/$b"; done
cp packaging/AppIcon.icns "$APP/Contents/Resources/AppIcon.icns"
VERSION=$(grep '^version' Cargo.toml | head -1 | cut -d'"' -f2)
cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>Live Audio Rack</string>
  <key>CFBundleDisplayName</key><string>Live Audio Rack</string>
  <key>CFBundleIdentifier</key><string>fi.liveaudiorack.app</string>
  <key>CFBundleExecutable</key><string>live-audio-menubar</string>
  <key>CFBundleIconFile</key><string>AppIcon</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$VERSION</string>
  <key>CFBundleVersion</key><string>$VERSION</string>
  <key>LSMinimumSystemVersion</key><string>13.0</string>
  <key>LSUIElement</key><true/>
  <key>NSMicrophoneUsageDescription</key><string>Live Audio Rack processes and records the sound of your microphone.</string>
</dict>
</plist>
PLIST

if [[ -n "${SIGN_IDENTITY:-}" ]]; then
  # Hardened runtime and a secure timestamp are required for notarization.
  # Sign the inner tool first, then the bundle with its main executable.
  OPTS=(--force --options runtime --timestamp --entitlements packaging/entitlements.plist --sign "$SIGN_IDENTITY")
  codesign $OPTS "$APP/Contents/MacOS/live-audio"
  codesign $OPTS "$APP"
else
  codesign --force --deep --sign - "$APP"
fi
codesign --verify --strict "$APP"
echo "Built $APP"

if [[ "${1:-}" == "--install" ]]; then
  mkdir -p ~/Applications
  rm -rf ~/Applications/"Live Audio Rack.app" ~/Applications/"Live Audio.app" # the second one is the old name
  cp -R "$APP" ~/Applications/
  echo "Installed to ~/Applications/Live Audio Rack.app"
fi
