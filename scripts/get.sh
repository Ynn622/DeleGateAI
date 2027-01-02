#!/bin/sh
# Install or update DeleGateAI on a Linux computer without a desktop:
#   curl -fsSL https://raw.githubusercontent.com/Ynn622/DeleGateAI/main/scripts/get.sh | sh
set -eu
main() {
    [ "$(uname -s)" = Linux ] || fail "這個安裝方式只適用 Linux，macOS 請用 Homebrew。"
    [ "$(id -u)" != 0 ] ||
        fail "請用平常使用 claude 或 codex 的帳號安裝，不要用 root。"
    [ ! -e /usr/bin/delegateai ] || fail "已經安裝桌面版，同一台電腦只能選一種。"
    case "$(uname -m)" in
    x86_64) arch=amd64 ;;
    aarch64 | arm64) arch=arm64 ;;
    *) fail "不支援 $(uname -m)。" ;;
    esac
    from=${DELEGATEAI_FROM:-https://github.com/Ynn622/DeleGateAI/releases/latest/download}
    name=delegateai-terminal-linux-$arch.tar.gz
    bin=$HOME/.local/bin
    tmp=$(mktemp -d)
    trap 'rm -rf "$tmp"' EXIT
    echo "正在下載 ${name}…"
    curl -fsSL "$from/$name" -o "$tmp/$name" || fail "下載失敗。"
    curl -fsSL "$from/$name.sha256" -o "$tmp/$name.sha256" || fail "下載失敗。"
    (cd "$tmp" && sha256sum -c "$name.sha256" >/dev/null 2>&1) || fail "檔案驗證不符，沒有安裝。"
    tar -xzf "$tmp/$name" -C "$tmp" delegateai
    mkdir -p "$bin"
    # Replaced as a whole, since it may be running.
    install -m755 "$tmp/delegateai" "$bin/delegateai.new"
    mv "$bin/delegateai.new" "$bin/delegateai"
    echo "✓ 已安裝 $("$bin/delegateai" version)"
    case ":$PATH:" in
    *":$bin:"*) run=delegateai ;;
    *)
        run=$bin/delegateai
        echo "  重新登入後，可以直接輸入 delegateai。"
        ;;
    esac
    if systemctl --user is-active delegateai >/dev/null 2>&1; then
        "$run" start
    elif [ -z "${DELEGATEAI_UPDATE:-}" ]; then
        echo "接著執行：$run"
    fi
}
fail() {
    echo "✗ $1" >&2
    exit 1
}
# Nothing runs until the whole file has arrived.
main
