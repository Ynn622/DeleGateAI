#!/bin/bash
# Source from the project root or any subdirectory.
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd -P)"
cd "$root"
export TMPDIR="$root/.local/tmp"
export CLANG_MODULE_CACHE_PATH="$root/.local/ModuleCache"
export CARGO_TARGET_DIR="${HUB_TARGET_DIR:-$root/.local/target}"
export CARGO_HOME="${HUB_CARGO_HOME:-$root/.local/cargo}"
mkdir -p "$TMPDIR" "$CLANG_MODULE_CACHE_PATH" "$CARGO_TARGET_DIR" "$CARGO_HOME" "$root/.local/logs"
if [[ -x "$root/.local/cargo/bin/cargo" && -d "$root/.local/rustup/toolchains" ]]; then
  export RUSTUP_HOME="$root/.local/rustup"
  export PATH="$root/.local/cargo/bin:$PATH"
fi
if [[ "$(uname -s)" == Darwin ]]; then
  export MACOSX_DEPLOYMENT_TARGET=13.0
fi
if ! command -v cargo >/dev/null; then
  echo "找不到 Cargo。請先依 docs/DEVELOPMENT.md 安裝 Rust。" >&2
  exit 1
fi
