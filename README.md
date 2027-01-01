<p align="center"><img src="assets/AppIcon.png" width="112" alt="DeleGateAI"></p>

<h1 align="center">DeleGateAI</h1>

<p align="center"><b>Delegate anywhere. Execute locally.</b><br>隨時隨地委派任務，讓 AI 在本機執行。</p>

<p align="center">人不在電腦前，也能用 Telegram 指揮自己 Mac 上的 <b>Claude Code</b> 和 <b>Codex</b>。</p>

## 這是做什麼的

DeleGateAI 是一個 Mac 選單列 App，把電腦上的 AI 助理接到你自己的 Telegram Bot。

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

需要一台 Mac（或有桌面的 Ubuntu 22.04 以上）、Telegram 帳號，以及已登入的 [Claude Code](https://code.claude.com/docs/en/setup) 或 [Codex CLI](https://developers.openai.com/codex/cli/)，兩個都用也可以。

**1. 用 [Homebrew](https://brew.sh) 安裝**　打開終端機執行：

```bash
brew tap ynn622/delegateai https://github.com/Ynn622/DeleGateAI
```

```bash
brew trust ynn622/delegateai && brew install delegateai
```

Ubuntu 改為到 [發行頁](https://github.com/Ynn622/DeleGateAI/releases/latest) 下載 `.deb`，按兩下安裝，再從應用程式清單打開。

**2. 打開 App**　選單列會出現門形圖示：

```bash
delegateai
```

**3. 照畫面連接 Telegram**　App 會一步步帶你建立 Bot、選擇助理並完成配對，不需要自己改設定檔。

![設定教學的第一步：建立專用 Bot](docs/images/step-0.png)

**4. 試一句話**　打開 Telegram 裡的 Claude Code 或 Codex 話題，傳送 `/new`，再打「只回覆 OK」。

更新時執行 `brew upgrade delegateai`，再從選單結束 App 並重新打開。

每一步的畫面、從原始碼安裝和疑難排解見 [安裝與連線說明](docs/INSTALL.md)。

## 功能

### 對話

- **每個助理一個話題**：Claude Code 和 Codex 分開，不會混在一起。
- **直接傳訊息**：接續目前的對話。
- **回覆舊訊息**：回到那一則所屬的對話。
- **開新對話**：`/new` 直接開始，`/projects` 選 `~/Projects` 裡的專案。
- **找回以前的對話**：`/history` 列出電腦上的對話，按號碼就能接續。
- **和桌面版相通**：電腦上開著的對話，會直接收到你從手機傳的訊息。

### 通知與結果

- **電腦跑完就通知**：附上對話名稱、專案、使用的模型和完整回答。
- **保留排版**：粗體、清單、表格和程式碼都正常顯示，太長會分成幾則。
- **看得到進度**：可以列出 AI 正在做的步驟，也可以只看結果。

### 授權與提問

- **在手機上決定**：允許一次、拒絕，或留到電腦上處理。
- **不會自動同意**：沒有按就不會放行。
- **回答 AI 的問題**：點選項，或直接回覆打字。

### 圖片

- **傳給 AI**：傳照片並寫上說明，一次多張會合併成同一個任務。
- **傳回手機**：AI 的回答提到專案裡的圖片時，會一起傳過來。

### 出狀況時

- **斷網會自動重試**：真的失敗會在手機告訴你，同一則不會執行兩次。
- **過期或中斷的任務**：電腦睡著太久，或 App 重開而沒跑完時，不會自己亂跑。手機會收到通知，按「仍要執行」才開始，24 小時內有效。

## 指令

輸入框下方有「新對話」「歷史對話」「停止任務」「狀態」四個按鈕，也可以輸入指令：

| 指令 | 用途 |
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
- **Token 放在系統鑰匙圈**，App 不對外開放連接埠。
- **訊息會經過 Telegram**：提問、回答、專案名稱和授權內容都會，請不要傳送密碼或機密文件。程式會遮蔽常見的金鑰格式，但無法涵蓋全部。
- **電腦要醒著**：睡眠或關機時無法執行。螢幕關閉或鎖定沒有關係。
- **還不支援**：圖片以外的檔案，Windows，以及沒有桌面的 Linux 主機。規劃中的項目見 [待辦](docs/TODO.md)。

## 文件

| 文件 | 內容 |
| --- | --- |
| [安裝與連線說明](docs/INSTALL.md) | 完整步驟、通知設定與疑難排解 |
| [版本紀錄](docs/CHANGELOG.md) | 每一版更新了什麼 |
| [架構與技術](docs/ARCHITECTURE.md) | 架構圖、技術棧與程式分工 |
| [開發說明](docs/DEVELOPMENT.md) | 從原始碼安裝、測試與發行 |
| [待辦](docs/TODO.md) | 還沒完成的項目 |

## 授權

[MIT](LICENSE)
