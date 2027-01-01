#!/bin/bash
# Build the version for computers without a desktop: one file that needs no system
# libraries. Linux only, with musl-tools installed. The last line is its path.
set -euo pipefail
source "$(dirname "$0")/env.sh"
case "$(uname -m)" in
  x86_64) arch=amd64 ;;
  aarch64) arch=arm64 ;;
  *) echo "不支援 $(uname -m)" >&2; exit 1 ;;
esac
target="$(uname -m)-unknown-linux-musl"
rustup target add "$target" >&2
cargo build --locked --release --manifest-path src-tauri/Cargo.toml --bin telegram-ai-hub \
  --no-default-features --features terminal --target "$target"
stage="$(mktemp -d)"
trap 'rm -r "$stage"' EXIT
install -m755 "$CARGO_TARGET_DIR/$target/release/telegram-ai-hub" "$stage/delegateai"
install -m644 LICENSE "$stage/LICENSE"
mkdir -p dist
name="delegateai-terminal-linux-$arch.tar.gz"
tar -czf "dist/$name" --owner=0 --group=0 -C "$stage" delegateai LICENSE
(cd dist && sha256sum "$name" >"$name.sha256")
echo "dist/$name"
