#!/bin/bash
# Build a package for Debian and Ubuntu. Linux only. The last line is its path.
set -euo pipefail
source "$(dirname "$0")/env.sh"
cargo build --locked --release --manifest-path src-tauri/Cargo.toml --bin telegram-ai-hub
version="$(awk -F'"' '/^version = / {print $2;exit}' src-tauri/Cargo.toml)"
arch="$(dpkg --print-architecture)"
stage="$(mktemp -d)"
trap 'rm -r "$stage"' EXIT
chmod 755 "$stage"
install -Dm755 "$CARGO_TARGET_DIR/release/telegram-ai-hub" "$stage/usr/bin/delegateai"
install -Dm644 src-tauri/icons/icon.png "$stage/usr/share/icons/hicolor/128x128/apps/delegateai.png"
install -Dm644 LICENSE "$stage/usr/share/doc/delegateai/copyright"
mkdir -p "$stage/usr/share/applications" "$stage/DEBIAN"
cat >"$stage/usr/share/applications/delegateai.desktop" <<DESKTOP
[Desktop Entry]
Type=Application
Name=DeleGateAI
Comment=Delegate anywhere. Execute locally.
Comment[zh_TW]=隨時隨地委派任務，讓 AI 在本機執行。
Exec=delegateai
Icon=delegateai
Categories=Development;
DESKTOP
cat >"$stage/DEBIAN/control" <<CONTROL
Package: delegateai
Version: $version
Architecture: $arch
Maintainer: Ynn622 <170182022+Ynn622@users.noreply.github.com>
Section: devel
Priority: optional
Homepage: https://github.com/Ynn622/DeleGateAI
Installed-Size: $(du -sk "$stage/usr" | cut -f1)
Depends: libc6 (>= 2.35), libwebkit2gtk-4.1-0, libgtk-3-0, libayatana-appindicator3-1, libdbus-1-3, xdg-utils
Recommends: gnome-keyring
Description: Control Claude Code and Codex from Telegram
 Sends messages from a private Telegram bot to the AI assistants on this
 computer, and brings back answers and permission requests.
CONTROL
mkdir -p dist
file="dist/delegateai_${version}_$arch.deb"
dpkg-deb --root-owner-group --build "$stage" "$file" >&2
echo "$file"
