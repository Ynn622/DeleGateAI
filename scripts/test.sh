#!/bin/bash
set -euo pipefail
source "$(dirname "$0")/env.sh"
if [[ "${1:-}" == "--terminal" ]]; then
  exec cargo test --release --locked --manifest-path src-tauri/Cargo.toml --bin telegram-ai-hub \
    --no-default-features --features terminal
fi
cargo test --release --locked --manifest-path src-tauri/Cargo.toml --bin telegram-ai-hub
if [[ "${1:-}" == "--ui" ]]; then
  cargo run --release --locked --manifest-path src-tauri/Cargo.toml --example wizard
  cargo run --release --locked --manifest-path src-tauri/Cargo.toml --example drawing
fi
