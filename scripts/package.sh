#!/bin/bash
set -euo pipefail
source "$(dirname "$0")/env.sh"
mkdir -p "$root/.local/archives" "$root/dist"
stage="$(mktemp -d "$root/.local/archives/source.XXXXXX")"
mkdir "$stage/DeleGateAI"
for file in README.md LICENSE .gitignore assets/{AppIcon.png,AppIcon.svg,TrayIcon.svg,TrayQuiet.svg} ui/{index.html,style.css,setup.js,icon.png} src-tauri/{Cargo.toml,Cargo.lock,tauri.conf.json,build.rs,Info.plist} src-tauri/icons/{icon.png,icon-quiet.png,tray.png,tray-quiet.png,AppIcon.icns,icon.ico} src-tauri/src/*.{rs,sql,sh} src-tauri/src/hub/*.rs src-tauri/fixtures/*.sh src-tauri/plugin/.claude-plugin/*.json src-tauri/plugin/hooks/* src-tauri/examples/*.rs docs/*.md docs/images/*.png scripts/*.sh; do
  mkdir -p "$stage/DeleGateAI/$(dirname "$file")"
  cp -p "$file" "$stage/DeleGateAI/$file"
done
version="$(awk -F'"' '/^version = / {print $2;exit}' src-tauri/Cargo.toml)"
archive="DeleGateAI-$version-source.zip"
(cd "$stage" && zip -q -X -r "$archive" DeleGateAI)
unzip -tq "$stage/$archive"
cp "$stage/$archive" "$root/dist/$archive"
cp docs/{INSTALL,ARCHITECTURE,CHANGELOG,TODO}.md "$root/dist/"
ditto docs/images "$root/dist/images"
