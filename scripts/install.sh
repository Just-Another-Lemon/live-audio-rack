#!/bin/zsh
# Builds and installs Live Audio Rack: the "Live Audio Rack" microphone driver and the app.
# Run from the repository folder: ./scripts/install.sh
# The driver step asks for your password, and all Mac audio stops for a few seconds.
set -euo pipefail
cd "$(dirname "$0")/.."

if [[ "$(uname)" != "Darwin" ]]; then
    echo "Live Audio Rack runs on macOS only." >&2
    exit 1
fi
if ! xcode-select -p >/dev/null 2>&1; then
    echo "The Xcode Command Line Tools are missing. Install them with:" >&2
    echo "    xcode-select --install" >&2
    echo "Then run ./scripts/install.sh again." >&2
    exit 1
fi
if ! command -v cargo >/dev/null 2>&1 && [[ -f "$HOME/.cargo/env" ]]; then
    source "$HOME/.cargo/env"
fi
if ! command -v cargo >/dev/null 2>&1; then
    echo "Rust is missing. Install it with:" >&2
    echo "    curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh" >&2
    echo "Then open a new Terminal window and run ./scripts/install.sh again." >&2
    exit 1
fi

echo "==> 1/3 Building the microphone driver"
./scripts/build-driver.sh

echo "==> 2/3 Building the app (the first build takes a few minutes)"
./scripts/bundle.sh --install

echo "==> 3/3 Installing the driver. macOS asks for your password."
echo "    All Mac audio stops for a few seconds. Do not do this during a call."
sudo ./scripts/install-driver.sh

echo
echo "Done. Live Audio Rack starts now. Allow microphone access when macOS asks."
echo "In Google Meet, Zoom or another app, select the microphone \"Live Audio Rack\"."
open "$HOME/Applications/Live Audio Rack.app"
