#!/bin/sh
# Installs dist/LiveAudio.driver and restarts the macOS audio service.
# All audio stops for a few seconds during the restart.
# Run: sudo ./scripts/install-driver.sh
set -eu
cd "$(dirname "$0")/.."

if [ "$(id -u)" -ne 0 ]; then
    echo "Run with sudo: sudo $0" >&2
    exit 1
fi
if [ ! -d dist/LiveAudio.driver ]; then
    echo "dist/LiveAudio.driver is missing. Run ./scripts/build-driver.sh first (without sudo)." >&2
    exit 1
fi

HAL=/Library/Audio/Plug-Ins/HAL
mkdir -p "$HAL"
rm -rf "$HAL/LiveAudio.driver"
cp -R dist/LiveAudio.driver "$HAL/"
chown -R root:wheel "$HAL/LiveAudio.driver"
find "$HAL/LiveAudio.driver" -type d -exec chmod 755 {} +
find "$HAL/LiveAudio.driver" -type f -exec chmod 644 {} +
chmod 755 "$HAL/LiveAudio.driver/Contents/MacOS/LiveAudioDriver"

killall coreaudiod 2>/dev/null || true
sleep 3
if system_profiler SPAudioDataType 2>/dev/null | grep -q "Live Audio:"; then
    echo "Installed. The microphone \"Live Audio\" is now available."
else
    echo "Installed, but macOS does not show the \"Live Audio\" device yet." >&2
    echo "Check the log: log show --last 2m --predicate 'process == \"coreaudiod\"' | grep -i liveaudio" >&2
    echo "Remove the driver with: sudo ./scripts/uninstall-driver.sh" >&2
    exit 2
fi
