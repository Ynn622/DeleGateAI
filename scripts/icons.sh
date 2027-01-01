#!/bin/bash
# Make every icon file from the drawings in assets/. macOS only.
set -euo pipefail
cd "$(dirname "$0")/.."
tmp=$(mktemp -d); trap 'rm -r "$tmp"' EXIT
sips -s format png assets/AppIcon.svg --out assets/AppIcon.png >/dev/null
sips -s format png assets/TrayIcon.svg --out "$tmp/tray.png" >/dev/null
sips -s format png assets/TrayQuiet.svg --out "$tmp/quiet.png" >/dev/null
# The app icon with a moon in the corner, for menu bars that show colours.
{
  sed '$d' assets/AppIcon.svg
  echo '<circle cx="770" cy="770" r="230" fill="#1f2937"/><path d="M780 625A150 150 0 1 0 915 800A125 125 0 0 1 780 625Z" fill="#fde68a"/></svg>'
} > "$tmp/quiet-colour.svg"
sips -s format png "$tmp/quiet-colour.svg" --out "$tmp/quiet-colour.png" >/dev/null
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
size "$tmp/quiet.png" 64 src-tauri/icons/tray-quiet.png
size "$tmp/quiet-colour.png" 128 src-tauri/icons/icon-quiet.png
sips -s format ico src-tauri/icons/icon.png --out src-tauri/icons/icon.ico >/dev/null
