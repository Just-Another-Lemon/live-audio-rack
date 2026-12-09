#!/bin/zsh
# Builds the installer dist/LiveAudioRack-<version>.pkg for Apple Silicon and Intel Macs.
# The installer puts the app in /Applications and the driver in /Library/Audio/Plug-Ins/HAL.
#
# Without the variables below it builds an unsigned test installer.
# For a release, set all of them:
#   APP_IDENTITY        "Developer ID Application: <name> (<team id>)"
#   INSTALLER_IDENTITY  "Developer ID Installer: <name> (<team id>)"
#   NOTARY_KEY_PATH     path to the App Store Connect API key (AuthKey_XXXX.p8)
#   NOTARY_KEY_ID       the key ID of that key
#   NOTARY_ISSUER_ID    the issuer ID of that key
set -euo pipefail
cd "$(dirname "$0")/.."

VERSION=$(grep '^version' Cargo.toml | head -1 | cut -d'"' -f2)
PKG="dist/LiveAudioRack-$VERSION.pkg"
WORK=dist/pkg-work
rm -rf "$WORK" "$PKG"
mkdir -p "$WORK/root/Applications" "$WORK/root/Library/Audio/Plug-Ins/HAL"

echo "==> Building the driver and the app ($VERSION)"
SIGN_IDENTITY="${APP_IDENTITY:-}" ./scripts/build-driver.sh
SIGN_IDENTITY="${APP_IDENTITY:-}" UNIVERSAL=1 ./scripts/bundle.sh
cp -R "dist/Live Audio Rack.app" "$WORK/root/Applications/"
cp -R dist/LiveAudioRack.driver "$WORK/root/Library/Audio/Plug-Ins/HAL/"

echo "==> Building the installer"
# Extended attributes would go into the installer as "._" files and break the
# code signatures of the app and the driver.
xattr -cr "$WORK/root" 2>/dev/null || true
export COPYFILE_DISABLE=1
# Install exactly to these paths. Without this, macOS Installer may "relocate" the
# update to another copy of the app that it finds on the disk.
pkgbuild --analyze --root "$WORK/root" "$WORK/components.plist" >/dev/null
i=0
while plutil -extract "$i.RootRelativeBundlePath" raw -o - "$WORK/components.plist" >/dev/null 2>&1; do
  plutil -replace "$i.BundleIsRelocatable" -bool NO "$WORK/components.plist"
  i=$((i + 1))
done
pkgbuild --root "$WORK/root" \
  --component-plist "$WORK/components.plist" \
  --scripts packaging/scripts \
  --identifier fi.liveaudiorack.pkg \
  --version "$VERSION" \
  --install-location / \
  --ownership recommended \
  --filter '/\.DS_Store$' \
  "$WORK/component.pkg"

sed -e "s/@VERSION@/$VERSION/g" packaging/distribution.xml > "$WORK/distribution.xml"
cp -R packaging/resources "$WORK/resources"
cp LICENSE "$WORK/resources/LICENSE.txt"
SIGN=()
[[ -n "${INSTALLER_IDENTITY:-}" ]] && SIGN=(--sign "$INSTALLER_IDENTITY" --timestamp)
productbuild --distribution "$WORK/distribution.xml" \
  --resources "$WORK/resources" \
  --package-path "$WORK" \
  $SIGN "$PKG"

if [[ -n "${NOTARY_KEY_PATH:-}" ]]; then
  echo "==> Notarizing with Apple (this takes a few minutes)"
  xcrun notarytool submit "$PKG" \
    --key "$NOTARY_KEY_PATH" --key-id "$NOTARY_KEY_ID" --issuer "$NOTARY_ISSUER_ID" \
    --wait
  xcrun stapler staple "$PKG"
  spctl --assess --type install --verbose "$PKG"
else
  echo "Note: not notarized. macOS blocks this installer on other Macs."
fi
echo "Built $PKG"
