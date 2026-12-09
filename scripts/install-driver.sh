#!/bin/sh
# Installs dist/LiveAudioRack.driver and restarts the macOS audio service.
# All audio stops for a few seconds during the restart.
# Run: sudo ./scripts/install-driver.sh
set -eu
cd "$(dirname "$0")/.."

if [ "$(id -u)" -ne 0 ]; then
    echo "Run with sudo: sudo $0" >&2
    exit 1
fi
if [ ! -d dist/LiveAudioRack.driver ]; then
    echo "dist/LiveAudioRack.driver is missing. Run ./scripts/build-driver.sh first (without sudo)." >&2
    exit 1
fi

HAL=/Library/Audio/Plug-Ins/HAL
mkdir -p "$HAL"
rm -rf "$HAL/LiveAudioRack.driver" "$HAL/LiveAudio.driver" # the second one is the old name
cp -R dist/LiveAudioRack.driver "$HAL/"
chown -R root:wheel "$HAL/LiveAudioRack.driver"
find "$HAL/LiveAudioRack.driver" -type d -exec chmod 755 {} +
find "$HAL/LiveAudioRack.driver" -type f -exec chmod 644 {} +
chmod 755 "$HAL/LiveAudioRack.driver/Contents/MacOS/LiveAudioRackDriver"

killall coreaudiod 2>/dev/null || true
sleep 3
if system_profiler SPAudioDataType 2>/dev/null | grep -q "Live Audio Rack:"; then
    echo "Installed. The microphone \"Live Audio Rack\" is now available."
else
    echo "Installed, but macOS does not show the \"Live Audio Rack\" device yet." >&2
    echo "Check the log: log show --last 2m --predicate 'process == \"coreaudiod\"' | grep -i liveaudiorack" >&2
    echo "Remove the driver with: sudo ./scripts/uninstall-driver.sh" >&2
    exit 2
fi
