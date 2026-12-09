#!/bin/sh
# Removes the Live Audio Rack driver and restarts the macOS audio service.
# Run: sudo ./scripts/uninstall-driver.sh
set -eu
if [ "$(id -u)" -ne 0 ]; then
    echo "Run with sudo: sudo $0" >&2
    exit 1
fi
rm -rf /Library/Audio/Plug-Ins/HAL/LiveAudioRack.driver /Library/Audio/Plug-Ins/HAL/LiveAudio.driver
killall coreaudiod 2>/dev/null || true
echo "Removed the Live Audio Rack driver."
