# 安裝與連線

整個過程大約 5 分鐘。開始前，請先確認：

- 你有 Telegram 帳號。
- 電腦上已經安裝並登入 [Claude Code](https://code.claude.com/docs/en/setup) 或 [Codex CLI](https://developers.openai.com/codex/cli/)，有其中一個就可以。

這份說明適用有桌面的電腦。沒有桌面的 Linux 主機請看 [終端機版](TERMINAL.md)，想從原始碼安裝請看 [開發說明](DEVELOPMENT.md)。

## 1. 安裝

### macOS（13 以上）

1. 安裝。`brew trust` 表示你信任這個來源，Homebrew 對非官方來源都要求這一步：

   ```bash
   brew tap ynn622/delegateai https://github.com/Ynn622/DeleGateAI
   ```

   ```bash
   brew trust ynn622/delegateai && brew install delegateai
   ```

2. 打開：

   ```bash
   delegateai
   ```

選單列會出現門形圖示，設定視窗也會跳出來。

### Ubuntu（22.04 以上）

1. 到 [發行頁](https://github.com/Ynn622/DeleGateAI/releases/latest) 下載 `.deb`。一般電腦選 `amd64`，ARM 電腦選 `arm64`。
2. 按兩下安裝，或在下載資料夾執行：

   ```bash
   sudo apt install ./delegateai_*.deb
   ```

3. 從應用程式清單打開 DeleGateAI。

右上角會出現門形圖示，設定視窗也會跳出來。

## 2. 連接 Telegram

照設定視窗的六個步驟做就好。之後想再看，點門形圖示 →「Bot 與連線」→「建立 Bot 與配對教學…」。下面畫面中的帳號都是示範。

**① 建立 Bot**　在 [@BotFather](https://t.me/BotFather) 傳送 `/newbot`，照指示取名，留著它給的 Token。請用新的 Bot，不要和其他服務共用。

![建立 Bot](images/step-0.png)

**② 開啟話題**　在 @BotFather 按 **Open App**，選你的 Bot → **Bot Settings** → **Threads Settings**，打開 **Threaded Mode**。建議也打開 **Disallow users to create new threads**。

![開啟話題](images/step-1.png)

**③ 選擇 AI 助理**　勾選 Claude Code、Codex，或兩個都選。之後可以再改。

![選擇 AI 助理](images/step-2.png)

**④ 驗證 Token**　把 Token 貼到設定視窗。只貼在這裡，不要傳給任何人。

![驗證 Token](images/step-3.png)

**⑤ 配對帳號**　用手機相機掃描 QR code，或按「開啟我的 Bot」，再在 Telegram 按「開始」，五分鐘內有效。沒看到「開始」時，按「複製配對指令」貼到 Bot 聊天室。回到電腦，確認是自己的帳號再按「確認配對」。

![配對帳號](images/step-4.png)

**⑥ 試一句話**　到 Bot 的 Claude Code 或 Codex 話題，傳送 `/new`，再傳「只回覆 OK」。收到回覆就完成了。

## 3. 讓電腦上的對話也通知手機

這個功能預設開啟，只差兩件事：

1. **有用 Codex**：在終端機輸入 `codex`，看到「Hooks need review」時按「Review hooks」。確認內容有 `telegram-ai-hub.sh`，再選擇信任。沒看到提示就輸入 `/hooks`。
2. 完全結束 Claude 和 Codex，再重新打開。

不想收通知，到選單的「通知與授權」取消勾選。

最後建議勾選「登入時自動啟動」，以後開機就會自己執行。

## 更新與移除

有新版時，選單的版本那一行會變成「更新到 …」，按下去會告訴你怎麼更新。App 每天向 GitHub 查一次最新版本號，不會傳送你的資料。

更新後不用重新配對。移除前，先從選單取消「登入時自動啟動」和「電腦跑完也通知 Telegram」，再結束 App。

### macOS

更新後從選單結束 App，再執行 `delegateai`。系統可能會再問一次能否取用鑰匙圈。

```bash
brew update && brew upgrade delegateai
```

移除：

```bash
brew uninstall delegateai
```

### Ubuntu

更新時下載新的 `.deb` 再安裝一次，然後從選單結束 App 並重新打開。

移除：

```bash
sudo apt remove delegateai
```

## 遇到問題

**連線與配對**

| 現象 | 怎麼辦 |
| --- | --- |
| 找不到門形圖示（macOS） | 選單列太滿時會藏起來，關掉幾個圖示即可。再執行一次 `delegateai` 可以打開設定視窗 |
| 找不到門形圖示（Ubuntu） | 確認系統的 AppIndicator 擴充功能已啟用。再打開一次 DeleGateAI 可以叫出設定視窗 |
| 傳 `/start` 沒有回覆 | 確認私聊的是同一個 Bot，再從選單按「重新連線」 |
| 配對逾時 | 按「重新連線」，改用新的配對指令 |
| 沒有出現話題 | 回到步驟 ② 確認 Threaded Mode 已開啟，再重新連線 |
| Telegram 不接受 Token，或 Bot 變成 Deleted Account | 在 @BotFather 用 `/mybots` 核對 Token。仍然不行就建立新的 Bot，從「設定新 Bot Token…」重新配對 |
| 409 收件衝突 | 有其他程式在用同一個 Bot，請改用新的 Bot |

**對話**

| 現象 | 怎麼辦 |
| --- | --- |
| 找不到 Claude Code 或 Codex | 確認在終端機能執行 `claude` 或 `codex`，再重新打開 App |
| 沒有常用按鈕 | 點輸入框旁的鍵盤圖示，或傳送 `/help` |
| 回覆「已排隊」 | 電腦上正在處理同一個對話，完成後會自動接著做 |
| Codex 註明「另開分支接續」 | 電腦的 Codex 正開著原對話，所以改在複製的對話裡繼續 |
| `/history` 看不到某個對話 | 已刪除或封存的對話不會列出 |
| `/new` 的對話沒出現在 Claude 桌面版 | 桌面版要開著。等你切到其他 App 或閒置 10 秒後才會加進去 |
| Claude 桌面版自己切換對話 | 正常，它要打開那個對話才能收到手機的訊息 |

**通知與授權**

| 現象 | 怎麼辦 |
| --- | --- |
| 電腦跑完沒有通知 | 傳 `/status` 確認已連線，再檢查上面第 3 節的兩件事 |
| 手機沒有跳出授權 | 到「通知與授權」確認已勾選。你正在用電腦，或 Codex 設定為自動審核時，不會問手機 |

## 資料放在哪裡

- **Token**：系統鑰匙圈的 `TelegramAIHub` 項目。
- **配對與對話對應**：`~/Library/Application Support/TelegramAIHub/`，Ubuntu 是 `~/.local/share/TelegramAIHub/`。沒有另外加密，也不要分享給別人。
- `TelegramAIHub` 是這個 App 以前的名字，沿用是為了讓舊使用者不必重新設定。

懷疑 Token 外洩時，立刻到 @BotFather 撤銷並換新。
