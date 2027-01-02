# 終端機版

給沒有桌面的 Linux 主機，例如用 SSH 連線的伺服器。有桌面的電腦請用 [一般版本](INSTALL.md)，同一台電腦只能選一種。

需要：

- x86_64 或 arm64 的 Linux，以及 `curl`。
- 已安裝並登入的 `claude` 或 `codex`。請用平常執行它們的帳號操作，不要用 root。
- 一個新的 Telegram Bot。每台電腦要用不同的 Bot，共用會互相搶訊息。

## 安裝與設定

```bash
curl -fsSL https://raw.githubusercontent.com/Ynn622/DeleGateAI/main/scripts/get.sh | sh
```

```bash
delegateai
```

第一次會依序請你選擇 AI 助理、貼上 Bot Token，接著用手機掃描終端機裡的 QR code 並按「開始」，再回終端機確認帳號。視窗太窄放不下 QR code 時，會改成顯示連結。建立 Bot 的畫面見 [安裝說明的步驟 ① ②](INSTALL.md#2-連接-telegram)。

最後它會問要不要在背景執行。如果顯示「登出後會停止」，照畫面執行那行 `sudo loginctl enable-linger …`，開機時才會自動啟動。

## 選單

設定好之後，同樣輸入 `delegateai` 就會開啟選單，用 ↑↓ 選擇、Enter 確定、Esc 返回或離開。離開選單不會停止背景執行的 DeleGateAI。

```text
DeleGateAI
● 已連線 @my_bot　執行中 0

❯ 靜音通知          關閉  ›
  AI 助理           Codex、Claude  ›
  通知與授權        開啟  ›
  Bot 與連線        ›
  開機時自動啟動    開啟
  查看紀錄
  更新              已是最新
  停止 DeleGateAI
```

## 終端機指令

也可以直接用指令，適合寫在腳本裡。Telegram 裡的 `/new` 等指令見 [README](../README.md#telegram-指令)。

| 終端機指令 | 作用 |
| --- | --- |
| `delegateai status` | 查看連線狀態 |
| `delegateai start`、`stop` | 在背景啟動，或停止並取消自動啟動 |
| `delegateai logs -f` | 持續顯示紀錄 |
| `delegateai run` | 在前景執行，適合沒有 systemd 的環境 |
| `delegateai setup` | 更換 Bot 或 AI 助理，不換 Bot 就不用重新配對 |
| `delegateai notify on`、`off` | 電腦跑完也通知 Telegram |
| `delegateai approvals on`、`off` | 電腦的授權也能在 Telegram 按 |
| `delegateai quiet 1h`、`30m`、`off` | 這段時間的訊息照收但不響 |
| `delegateai update` | 更新到最新版 |
| `delegateai logout` | 停止並刪除 Token |

- **更新**：在選單選「更新」，或執行 `delegateai update`，背景服務會自動重新啟動。0.14.0 以前的版本沒有這項，請再執行一次安裝指令。打開選單時會向 GitHub 查詢最新版本號。
- **移除**：先執行 `delegateai logout`，再刪除 `~/.local/bin/delegateai`。

## 和一般版本的差別

- **Token** 存在 `~/.local/share/TelegramAIHub/token`，只有你的帳號能讀（權限 `0600`），沒有另外加密。主機管理員，以及用你的帳號執行的程式（包括 AI 助理）都讀得到。懷疑外洩時，立刻到 @BotFather 撤銷。
- **授權** 一律先問手機，因為它無法知道你是否正在用這台電腦。你在終端機使用 Codex 時若覺得要等，執行 `delegateai approvals off`。

## 遇到問題

| 現象 | 怎麼辦 |
| --- | --- |
| 找不到 `delegateai` | 重新登入，或執行 `~/.local/bin/delegateai` |
| 找不到 `claude` 或 `codex` | 確認在同一個終端機能執行。之後換了安裝位置，要再執行一次 `delegateai start` |
| 說不能使用 systemd | 直接用該帳號登入，不要用 `su` 切換。沒有 systemd 時用 `delegateai run` |
| 沒有回應 | 先看 `delegateai status`，再看 `delegateai logs` |
