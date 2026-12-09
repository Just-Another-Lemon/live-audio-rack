#!/bin/zsh
# Draws the app icon in every size and writes packaging/AppIcon.icns.
# Run this only after a change to packaging/make-icon.swift; the .icns is in git.
set -euo pipefail
cd "$(dirname "$0")/.."
WORK=$(mktemp -d)
swiftc -O -o "$WORK/make-icon" packaging/make-icon.swift
SET="$WORK/AppIcon.iconset"
mkdir "$SET"
for s in 16 32 128 256 512; do
  "$WORK/make-icon" "$SET/icon_${s}x${s}.png" $s
  "$WORK/make-icon" "$SET/icon_${s}x${s}@2x.png" $((s * 2))
done
iconutil -c icns -o packaging/AppIcon.icns "$SET"
rm -rf "$WORK"
echo "Wrote packaging/AppIcon.icns"
