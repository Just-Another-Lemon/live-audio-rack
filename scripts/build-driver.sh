#!/bin/sh
# Builds dist/LiveAudioRack.driver (universal arm64 + x86_64) and signs it ad hoc.
set -eu
cd "$(dirname "$0")/.."

OUT=dist/LiveAudioRack.driver
rm -rf "$OUT"
mkdir -p "$OUT/Contents/MacOS"
cp driver/Info.plist "$OUT/Contents/Info.plist"

clang -bundle -O2 -Wall -Wextra -Werror \
    -arch arm64 -arch x86_64 -mmacosx-version-min=12.0 \
    -fvisibility=hidden \
    -framework CoreFoundation -framework CoreAudio \
    -o "$OUT/Contents/MacOS/LiveAudioRackDriver" driver/LiveAudioRackDriver.c

codesign --force --sign - "$OUT"
echo "built $OUT"
