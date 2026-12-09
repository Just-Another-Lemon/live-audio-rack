#!/bin/zsh
# Removes the Live Audio Rack app (a source build or an installer build) and its microphone driver.
# Your settings (~/.config/live-audio) and recordings stay. Delete them yourself if you want.
# The driver step asks for your password, and all Mac audio stops for a few seconds.
set -euo pipefail
cd "$(dirname "$0")/.."

pkill -f "Live Audio Rack.app/Contents/MacOS/live-audio-menubar" 2>/dev/null || true
rm -rf "$HOME/Applications/Live Audio Rack.app"
sudo rm -rf "/Applications/Live Audio Rack.app"
echo "Removed the app."
sudo ./scripts/uninstall-driver.sh
echo "Live Audio Rack is uninstalled."
