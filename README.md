<p align="center"><img src="assets/AppIcon.png" width="112" alt="DeleGateAI"></p>

<h1 align="center">DeleGateAI</h1>

<p align="center"><b>Delegate anywhere. Execute locally.</b><br>隨時隨地委派任務，讓 AI 在本機執行。</p>

<p align="center">人不在電腦前，也能用 Telegram 指揮自己電腦上的 <b>Claude Code</b> 和 <b>Codex</b>。</p>

## 這是做什麼的

DeleGateAI 在 macOS 或 Linux 上執行，把電腦上的 AI 助理接到你自己的 Telegram Bot。

- **出門也能繼續**：在手機傳一句話，AI 就在你的電腦上、你的專案裡動手，做完把結果傳回來。
- **不用守在電腦前**：電腦上的對話跑完會通知手機，直接回覆那則通知就能接著聊。
- **需要你決定時找得到你**：AI 要執行指令或問問題時，手機會跳出按鈕。

完成的訊息長這樣：

> ✅ **整理首頁版面**
> 📁 MyWebsite
>
> ⭐️ **Claude Code** · Opus 5.6：
> 已經把導覽列改成兩欄，手機版也檢查過了……

## 安裝

開始前，請先確認：

- 你有 Telegram 帳號。
- 電腦上已經安裝並登入 [Claude Code](https://code.claude.com/docs/en/setup) 或 [Codex CLI](https://developers.openai.com/codex/cli/)，有其中一個就可以。

接著依你的電腦選擇安裝方式：

| 你的電腦 | 安裝方式 |
| --- | --- |
| Mac（macOS 13 以上） | [Homebrew](#macos) |
| 有桌面的 Ubuntu（22.04 以上） | [`.deb` 安裝檔](#ubuntu-桌面) |
| 沒有桌面的 Linux，例如遠端主機 | [終端機版](#linux-終端機) |

### macOS

1. 用 [Homebrew](https://brew.sh) 安裝：

   ```bash
   brew tap ynn622/delegateai https://github.com/Ynn622/DeleGateAI
   ```

   ```bash
   brew trust ynn622/delegateai && brew install delegateai
   ```

2. 打開 App，選單列會出現門形圖示：

   ```bash
   delegateai
   ```

3. 照設定視窗的步驟[連接 Telegram](#連接-telegram)。

### Ubuntu 桌面

1. 到[發行頁](https://github.com/Ynn622/DeleGateAI/releases/latest)下載 `.deb`。一般電腦選 `amd64`，ARM 電腦選 `arm64`。
2. 按兩下安裝。
3. 從應用程式清單打開 DeleGateAI，右上角會出現門形圖示。
4. 照設定視窗的步驟[連接 Telegram](#連接-telegram)。

### Linux 終端機

1. 用平常執行 `claude` 或 `codex` 的帳號安裝，不要用 root：

   ```bash
   curl -fsSL https://raw.githubusercontent.com/Ynn622/DeleGateAI/main/scripts/get.sh | sh
   ```

2. 開始設定，照畫面回答問題來[連接 Telegram](#連接-telegram)：

   ```bash
   delegateai
   ```

### 連接 Telegram

三種安裝方式都一樣，畫面會一步步帶你建立 Bot、選擇助理並完成配對，不需要自己改設定檔。

![設定教學的第一步：建立專用 Bot](docs/images/step-0.png)

完成後，打開 Telegram 裡的 Claude Code 或 Codex 話題，傳送 `/new`，再打「只回覆 OK」試試看。

更新、移除和疑難排解見 [安裝與連線說明](docs/INSTALL.md)，終端機版見 [終端機版說明](docs/TERMINAL.md)。

## 使用細節

- **話題**：Claude Code 和 Codex 各有一個話題。直接傳訊息會接續目前的對話，回覆某則舊訊息則回到那則所屬的對話。
- **和電腦相通**：手機找得到電腦上原有的對話。在 Mac 上，正開著的對話通常會直接收到手機傳的訊息。
- **回答內容**：粗體、清單、表格和程式碼都正常顯示，太長會分成幾則。想看 AI 正在做什麼，可以開啟詳細進度。
- **授權**：可以允許一次、拒絕，或留到電腦上處理。沒有按就不會放行。會刪除檔案、推送到遠端這類動作會標上 ⚠️。
- **少按幾次**：按「這個對話都允許」後，同一個對話的一般操作會自動放行，有 ⚠️ 的仍然每次都問。App 重開就失效，也可以隨時恢復。
- **額度提醒**：Claude Code 或 Codex 的額度剩 20% 和 10% 時會通知你，並寫上什麼時候重置。
- **靜音通知**：開會時從電腦選單選一段時間，訊息照收但不響，時間到自動恢復。
- **暫停**：想專心用電腦時，從選單暫停 DeleGateAI，手機就收不到也傳不進來。暫停時傳的訊息，恢復後由你決定要不要執行。
- **圖片**：可以傳照片給 AI，一次多張算同一個任務。回答提到專案裡的圖片時，也會一起傳回來。Claude App 在對話裡畫的流程圖和圖表，會自動變成圖片傳過來（Mac 版）。
- **斷網或中斷**：斷網會自動重試，同一則不會執行兩次。電腦睡著太久或 App 重開而沒跑完的任務，要你按「仍要執行」才會開始。

## Telegram 指令

在 Telegram 的話題裡使用。輸入框下方有「新對話」「歷史對話」「停止任務」「狀態」四個按鈕，也可以輸入指令：

| Telegram 指令 | 用途 |
| --- | --- |
| `/new` | 開新對話，不綁專案 |
| `/projects` | 在專案中開新對話 |
| `/history` | 接續以前的對話 |
| `/current` | 查看目前的對話與資料夾 |
| `/stop` | 選擇要停止的任務 |
| `/status` | 剩餘額度、重置時間與連線狀態 |
| `/settings` | 顯示詳細進度，或只看結果 |
| `/help` | 操作說明，按鈕不見時也用它叫回來 |

## 隱私與限制

- **只有你能用**：使用自己的 Bot，配對時要在電腦上確認帳號，其他人和群組傳的訊息都不會執行。
- **Token 放在系統鑰匙圈**（終端機版放在只有你的帳號能讀的檔案），App 不對外開放連接埠。
- **訊息會經過 Telegram**：提問、回答、專案名稱和授權內容都會，請不要傳送密碼或機密文件。程式會遮蔽常見的金鑰格式，但無法涵蓋全部。
- **電腦要醒著**：睡眠或關機時無法執行。螢幕關閉或鎖定沒有關係。
- **還不支援**：圖片以外的檔案，以及 Windows。規劃中的項目見 [待辦](docs/TODO.md)。

## 文件

| 文件 | 內容 |
| --- | --- |
| [安裝與連線說明](docs/INSTALL.md) | 完整步驟、通知設定與疑難排解 |
| [終端機版](docs/TERMINAL.md) | 在沒有桌面的 Linux 主機上安裝與使用 |
| [版本紀錄](docs/CHANGELOG.md) | 每一版更新了什麼 |
| [架構與技術](docs/ARCHITECTURE.md) | 架構圖、技術棧與程式分工 |
| [開發說明](docs/DEVELOPMENT.md) | 從原始碼安裝、測試與發行 |
| [待辦](docs/TODO.md) | 還沒完成的項目 |

## 授權

[MIT](LICENSE)
