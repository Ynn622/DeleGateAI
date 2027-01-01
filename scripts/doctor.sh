#!/bin/bash
set -euo pipefail
source "$(dirname "$0")/env.sh"
rustc --version
cargo --version
if [[ "$(uname -s)" == Darwin ]]; then
  xcrun --find clang
  export PATH="/opt/homebrew/bin:/usr/local/bin:$HOME/.local/bin:$PATH"
fi
for name in codex claude; do
  if command -v "$name" >/dev/null; then
    "$name" --version
  else
    echo "找不到 $name。可先建置，該話題要等安裝後才能使用。"
  fi
done
echo "已檢查工具，未登入或呼叫 AI。"
