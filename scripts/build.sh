#!/bin/bash
set -euo pipefail
source "$(dirname "$0")/env.sh"
cargo build --locked --release --manifest-path src-tauri/Cargo.toml --bin telegram-ai-hub
if [[ "$(uname -s)" != Darwin ]]; then
  echo "$CARGO_TARGET_DIR/release/telegram-ai-hub"
  exit 0
fi
mkdir -p "$root/.local/Build"
app="$(mktemp -d "$root/.local/Build/rust.XXXXXX")/DeleGateAI.app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "$CARGO_TARGET_DIR/release/telegram-ai-hub" "$app/Contents/MacOS/DeleGateAI"
cp src-tauri/Info.plist "$app/Contents/"
cp src-tauri/icons/AppIcon.icns "$app/Contents/Resources/"
plutil -lint "$app/Contents/Info.plist" >&2
# A fixed identity keeps the keychain permission across updates. The file holds the
# hash of a certificate from `security find-identity -v -p codesigning`.
identity=-
if [[ -s "$root/.local/sign-identity" ]]; then
  identity="$(<"$root/.local/sign-identity")"
fi
codesign --force --timestamp=none --sign "$identity" "$app"
codesign --verify --strict "$app"
echo "$app"
