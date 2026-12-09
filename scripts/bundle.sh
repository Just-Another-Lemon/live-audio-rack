#!/bin/zsh
# Builds "Live Audio.app" (menu bar app) into dist/. Use --install to copy it to ~/Applications.
set -euo pipefail
cd "$(dirname "$0")/.."
cargo build --release
APP="dist/Live Audio.app"
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp target/release/live-audio-menubar "$APP/Contents/MacOS/live-audio-menubar"
cp target/release/live-audio "$APP/Contents/MacOS/live-audio"
VERSION=$(grep '^version' Cargo.toml | head -1 | cut -d'"' -f2)
cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>Live Audio</string>
  <key>CFBundleDisplayName</key><string>Live Audio</string>
  <key>CFBundleIdentifier</key><string>local.live-audio-tools.menubar</string>
  <key>CFBundleExecutable</key><string>live-audio-menubar</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$VERSION</string>
  <key>CFBundleVersion</key><string>$VERSION</string>
  <key>LSMinimumSystemVersion</key><string>13.0</string>
  <key>LSUIElement</key><true/>
  <key>NSMicrophoneUsageDescription</key><string>Live Audio käsittelee mikrofonisi äänen ja tallentaa sen.</string>
</dict>
</plist>
PLIST
codesign --force --deep --sign - "$APP"
echo "Built $APP"
if [[ "${1:-}" == "--install" ]]; then
  mkdir -p ~/Applications
  rm -rf ~/Applications/"Live Audio.app"
  cp -R "$APP" ~/Applications/
  echo "Installed to ~/Applications/Live Audio.app"
fi
