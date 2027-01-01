#!/bin/bash
# Make every icon file from the two drawings in assets/. macOS only.
set -euo pipefail
cd "$(dirname "$0")/.."
tmp=$(mktemp -d); trap 'rm -r "$tmp"' EXIT
sips -s format png assets/AppIcon.svg --out assets/AppIcon.png >/dev/null
sips -s format png assets/TrayIcon.svg --out "$tmp/tray.png" >/dev/null
size() { sips -z "$2" "$2" "$1" --out "$3" >/dev/null; }
mkdir "$tmp/AppIcon.iconset"
for n in 16 32 128 256 512; do
  size assets/AppIcon.png $n "$tmp/AppIcon.iconset/icon_${n}x$n.png"
  size assets/AppIcon.png $((n * 2)) "$tmp/AppIcon.iconset/icon_${n}x$n@2x.png"
done
iconutil -c icns "$tmp/AppIcon.iconset" -o src-tauri/icons/AppIcon.icns
size assets/AppIcon.png 128 src-tauri/icons/icon.png
size assets/AppIcon.png 160 ui/icon.png
size "$tmp/tray.png" 64 src-tauri/icons/tray.png
sips -s format ico src-tauri/icons/icon.png --out src-tauri/icons/icon.ico >/dev/null
