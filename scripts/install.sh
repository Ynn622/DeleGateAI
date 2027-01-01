#!/bin/bash
set -euo pipefail
source "$(dirname "$0")/env.sh"
[[ "$(uname -s)" == Darwin ]] || { echo "此安裝腳本僅適用 macOS，其他平台請參考 docs/INSTALL.md。"; exit 1; }
dest="${HUB_INSTALL_DIR:-/Applications}/DeleGateAI.app"
if [[ -e "$dest" || -L "$dest" ]]; then
  echo "已有 $dest。請退出舊版並移到其他位置備份。"
  exit 1
fi
bash scripts/doctor.sh
bash scripts/test.sh
app="$(bash scripts/build.sh)"
mkdir -p "$(dirname "$dest")"
ditto "$app" "$dest"
codesign --verify --strict "$dest"
echo "安裝完成，請開啟 $dest"
