# 架構與技術

適用於 0.15.0。DeleGateAI 是單一的桌面程式，支援 macOS 與 Ubuntu：一端用 HTTPS 連到 Telegram，另一端在本機啟動 Claude Code 與 Codex。沒有自己的伺服器，也不開放對外連接埠。

## 整體架構

```mermaid
flowchart TB
  phone["手機<br/>Telegram"] <--> tg["Telegram<br/>Bot API"]
  subgraph mac["你的 Mac"]
    subgraph app["DeleGateAI"]
      ui["選單列與設定視窗，或終端機<br/>desktop.rs、ui/、terminal.rs"]
      service["連線與配對<br/>service.rs"]
      hub["主迴圈<br/>hub.rs、hub/"]
      db[("SQLite<br/>對話、任務、待送結果")]
      agents["執行 AI<br/>agents.rs"]
      live["送進開著的對話<br/>live.rs"]
      notify["通知與授權<br/>notify.rs、ask.rs"]
    end
    key["系統鑰匙圈或私人檔案<br/>Bot Token"]
    cli["Claude Code CLI<br/>Codex CLI"]
    desk["桌面版與終端機裡<br/>開著的對話"]
  end
  tg <-->|"HTTPS 長輪詢"| hub
  ui --> service --> hub
  service --- key
  hub --- db
  hub --> agents -->|"標準輸入輸出"| cli
  hub --> live -->|"外掛"| desk
  hub <--> notify <-->|"hook"| desk
```

## 一則訊息怎麼走

```mermaid
sequenceDiagram
  actor P as 手機
  participant T as Telegram
  participant H as DeleGateAI
  participant D as SQLite
  participant A as Claude Code 或 Codex
  P->>T: 傳送訊息
  T->>H: 長輪詢取得更新
  H->>H: 核對帳號與話題，找出對話
  H->>D: 同時寫入任務與收件位置
  H->>A: 啟動或接續對話
  opt 需要授權
    A->>H: 請求允許
    H->>P: 顯示按鈕
    P->>H: 允許一次或拒絕
    H->>A: 回覆決定
  end
  A->>H: 回答
  H->>D: 結果放進待送區
  H->>P: 傳送結果
  H->>D: 送達後移除
```

收到訊息後的處理方式：

```mermaid
flowchart TD
  in["收到訊息"] --> who{"是本人，且在<br/>已啟用的話題？"}
  who -->|"否"| no["不執行"]
  who -->|"是"| late{"超過 10 分鐘？"}
  late -->|"是"| ask["通知並附「仍要執行」"]
  late -->|"否"| queue["排隊"]
  ask -->|"24 小時內按下"| queue
  queue --> open{"對話在電腦上開著？"}
  open -->|"是"| send["送進那個對話"]
  open -->|"否"| run["由 App 啟動 CLI 接續"]
  send --> done["結果傳回手機"]
  run --> done
```

## 技術棧

| 用途 | 技術 | 說明 |
| --- | --- | --- |
| 語言 | Rust | 單一執行檔，不需要 Node.js 背景程序 |
| 桌面外殼 | Tauri 2 | 選單列、設定視窗、登入時啟動 |
| 設定畫面 | HTML、CSS、JavaScript | 用系統內建的 WebKit 顯示，沒有前端框架與建置步驟 |
| 非同步執行 | Tokio | 同時處理收件、AI 程序與計時 |
| 網路 | reqwest | 對 Telegram 的 HTTPS 連線，所有請求共用 |
| 資料 | SQLite（rusqlite） | 對話、任務、訊息對應與待送結果 |
| 憑證 | keyring | Token 存在系統鑰匙圈，終端機版存在權限 `0600` 的檔案 |
| Codex | app-server | 以標準輸入輸出通訊 |
| Claude Code | stream-json 與自製外掛 | 前者執行任務，後者把訊息送進開著的對話 |
| 電腦端事件 | hook 與 kqueue | hook 把事件寫成檔案，系統立刻通知 App |

## 運作細節

### 連線與配對

- Rust 從系統憑證庫取得 Token。新 Token 先經 getMe 與 getWebhookInfo 檢查。設定頁不會取得已保存的 Token。
- 首次配對使用一次性指令與本機確認，依 Bot ID 保存 JSON。已配對時沿用 owner、codex、claude、offset。agents 記錄啟用的助理。停用會保留話題 ID 並拒絕該話題的新任務及按鈕操作。每則訊息檢查私人聊天、發送者及話題。
- 透過 HTTPS getUpdates 長輪詢，不開放對外伺服器。SQLite 有 sessions、messages、jobs、meta 及 outbox 五張表。排隊時保存訊息映射、提示及更新位置，完成時移除提示並寫入待送結果。
- 連線後會為話題設定圖示，Codex 用 💻、Claude 用 ⭐️。每個話題只設定一次，之後手動更改會保留。

### 任務、重試與恢復

- 每個 Session 可同時執行一項任務。Codex 以 app-server 標準輸入輸出通訊，Claude Code 使用 stream-json。授權按鈕使用一次性識別碼，逾時或無法轉交時拒絕。
- 網路中斷會退避重試，從 outbox 重新傳送結果。Telegram 已收件但資料庫尚未記錄時中斷，仍有可能重複傳送結果。 收件處理失敗而任務尚未寫入資料庫時，不確認該則更新，由 Telegram 重送，最多 3 次，之後在手機告知。任務編號就是更新編號，且與收件位置在同一次交易寫入，因此不會重複執行。
- 任務不會自行重跑。訊息送達時已超過 10 分鐘，或 App 重新啟動時任務尚未完成，都會保留任務內容並傳送附「仍要執行」按鈕的通知。按鈕資料是 `again<任務編號>`，不依賴記憶體，重新啟動後仍有效。按下後以單一 SQL 更新改回排隊，重複按只會成功一次。24 小時後清除內容。
- jobs.mid 記住提問的 Telegram 訊息，outbox.reply 讓結果以回覆方式送出，長文只有第一則回覆。任務 1.5 秒內沒有結果時先送「已收到」，結束後刪除。交給桌面 Claude 的訊息，以對話紀錄中最後一則使用者訊息核對，避免把電腦上原本的工作誤認為回答；Codex 沒有核對，依送出順序對應。

### 完成通知與訊息格式

- 完成通知預設開啟，手動關閉時以 notify.off 記住。連線後在已選助理的設定，也就是 Claude Code 的 settings.json 與 Codex 的 hooks.json 各附加一個 Stop hook，保留其他工具的項目，並另存 .telegramaihub.bak。hook 只把完成事件寫入資料目錄的 inbox，Hub 每 10 秒讀取後刪除並經 outbox 傳送。Hub 自己啟動的 CLI 帶有 TELEGRAM_AI_HUB 環境變數，不會重複通知。
- 最終結果與完成通知以 sendRichMessage 傳送，保留清單、表格和程式碼區塊。Telegram 會把標題置中且不能調整，因此標題改用靠左的粗體。第一行是狀態與對話名稱，第二行是專案資料夾，接著是 AI 名稱與回答。對話名稱取自 Claude 對話檔的 custom-title 或 Codex 的 session_index.jsonl，兩者都沒有正式文件；讀不到時改用第一則提問的開頭或資料夾名稱。長文約 12000 字分段。Telegram 不接受排版時改送純文字。選單與授權詢問維持純文字，讓指令原樣顯示。
- 兩個 hook 都呼叫資料目錄的 telegram-ai-hub.sh，內容來自 src/hook.sh，連線時安裝或更新。Codex 信任的是設定中的那一行，因此腳本更新不需重新信任。

### 電腦端授權

- 電腦端授權由 PermissionRequest hook 把請求放進 ask 資料夾並等待回覆檔。macOS 以 kqueue 得知資料夾變動並立刻處理，其他系統每半秒查看一次。所有 Telegram 請求共用一條 HTTP/2 連線。沒有回覆就不做決定，由電腦照常詢問。App 未執行、結束、關閉此功能，或手機上無法完整顯示時都走這條路。內容超過一則訊息時，先傳完整內容的檔案，再傳有按鈕的卡片。疑似密碼的部分會遮蔽並註明；遮住的部分可能含有指令時，手機上只能拒絕或留給電腦。
- Claude Code 會同時在電腦與手機詢問，先回答者生效，手機期限 10 分鐘。電腦上先回答時 Claude Code 不會結束 hook，因此每半秒查看對話紀錄，出現該次工具呼叫的結果就收掉手機上的按鈕。Codex 要等 hook 結束才在電腦詢問，因此電腦 60 秒內有操作時不轉送，否則最多等 2 分鐘。由手機送進去的 Codex 訊息一律轉送，期限 10 分鐘。對話設定為由 Codex 自己審核（approvals_reviewer 為 auto_review）時一律不轉送，因為電腦上也不會問人；hook 會在 Codex 自己審核之前執行，轉送只會卡住工作。這項設定讀自對話紀錄最後一筆 turn_context，格式沒有正式文件，讀不到時照常轉送。
- 授權內容由 danger.rs 判斷是否需要留意：拆解 shell 指令（含引號、管線、`$()` 與 `bash -c`），並檢查寫入的檔案是否在專案外。它看不到腳本檔的內容，只是提醒，不是防護。看不懂的寫法一律當成需要留意。
- 「這個對話都允許」以對話的原生 ID 記在記憶體，不寫入硬碟。只放行指令、專案內的檔案修改、讀取與網頁查詢，而且不能有需要留意的地方或被遮蔽的指令；MCP 與其他工具一律詢問。
- 額度每 10 分鐘讀一次：Codex 用 app-server 的 account/rateLimits/read，Claude Code 用 stream-json 的 get_usage 控制要求。兩者都不送出對話，也不耗額度。get_usage 沒有正式文件，讀不到時保留上次的數字。
- 靜音通知把結束時間寫在資料夾的 quiet 檔，傳送時加上 disable_notification。選單與終端機指令寫的是同一個檔案。
- 桌面版的「暫停」會結束連線，並移除 inbox 與 ask 資料夾，hook 因此不留通知也不等手機，授權直接在電腦上問。恢復時記下時間，更早傳來的訊息一律附「仍要執行」按鈕，不自動執行。
- App 啟動的 Claude Code 不使用 HTTP hook。Clawd on Desk 會透過它自動拒絕沒有視窗的工作階段，使手機的決定失效。

### 與桌面版相通

- Codex 同一對話只允許一個程式寫入。桌面 App 正開著該對話時，以 codex queue 把訊息交給它執行，回答由完成通知送回手機。Codex 拒收或通知未開啟時，改用 thread/fork 另開分支並註明。送達結果不明時回報失敗，不改用其他方式重送。
- 送出 Claude 任務前會讀取 ~/.claude/sessions 的狀態。對話仍在電腦上執行時先排隊。此格式沒有正式文件，讀不到時視為未忙碌。 對話裡裝有本 App 的外掛時改走直接送入：App 把訊息放進 send 資料夾，外掛取走後以使用者輸入送出，忙碌時由該對話自行排隊。桌面版只替點開過的對話啟動程式，閒置 30 分鐘後結束，因此沒有程式時先以 `claude://resume` 連結請它在背景打開側邊欄裡的該對話，最多等 8 秒。2.5 秒內沒有取走就收回，改用 CLI 接續，同一則不會執行兩次。
- /new 建立不綁專案的對話，工作目錄是 ~/TelegramAIHub 底下各自獨立的資料夾。不使用家目錄，避免 AI 直接取得其中所有檔案的寫入範圍。/projects 才會列出 ~/Projects。 有 Claude 桌面版時，Claude 的 /new 改在其 scratch-workspaces/<帳號>/<組織>/scratch-<UTC 日期>-<6 位十六進位> 建立資料夾，桌面版依此路徑顯示為無資料夾。桌面版會清除沒有對話使用的資料夾：空的 1 小時、有檔案的 7 天沒有變動（讀自桌面版程式），因此送出任務與匯入前會補建被清掉的空資料夾。Codex 的 /new 在 ~/Documents/Codex 存在時改用其下的 <日期>/telegram-<時分>，Codex 桌面版依此路徑視為無專案；macOS 若詢問「文件」權限，3 秒內沒有允許就改用 ~/TelegramAIHub。Claude 的 /new 對話第一次完成後記為待匯入（meta 的 import<對話 ID>），每 10 秒檢查，桌面版開著且不會打斷使用時以 `claude://resume` 匯入，每次一個，最多試 3 次。匯入後沒人在桌面版用過的對話，其程式在 ~/.claude/sessions 標為 spare，會把外掛送入的訊息一直排隊（2.1.358 實測），因此這段期間仍走 CLI。

### 圖片

- 收到的圖片以任務編號存放。Claude 以 base64 內容區塊接收，Codex 以 localImage 接收。電腦正開著的 Codex 對話只能收文字，因此改附圖片路徑。
- 傳回手機的圖片經 outbox 排在回答之後。路徑先解析連結與 ..，再確認位於專案或該對話的 Codex 產圖資料夾，並以檔案內容判斷格式。Telegram 拒收照片時改以檔案傳送。
- Claude App 畫的圖（show_widget 工具）是網頁片段，不是檔案。完成通知到達時，從對話紀錄取出最近一輪的片段，補上 App 提供的樣式後，在背景的 WKWebView 畫成 PNG，再排進 outbox。文字不等圖片，先列出圖號與名稱，圖片說明用同一個名稱。頁面只能連到 App 允許的幾個來源，讀不到本機檔案。無法畫時改傳一句提示。

## 程式檔分工

| src-tauri/ 內的位置 | 用途 |
| --- | --- |
| src/main.rs | 啟動環境，依編譯功能進入桌面版或終端機版 |
| src/desktop.rs | 選單列、設定視窗與桌面命令（功能 `desktop`，預設） |
| src/pictures.rs | 讓 macOS 27 顯示選單項目的圖示 |
| src/terminal.rs | 終端機設定、管理指令與 systemd 服務（功能 `terminal`，不含 Tauri） |
| src/terminal/menu.rs、screen.rs | 終端機選單，以及方向鍵與畫面更新 |
| src/terminal/update.rs | 終端機版的更新，執行編譯時一起放入的 scripts/get.sh |
| src/release.rs、qr.rs | 向 GitHub 查最新版本號；配對連結的 QR code |
| src/ai.rs | 支援的 AI 名單 |
| src/service.rs | 配對、系統憑證庫、重連與背景執行 |
| src/telegram.rs、rich.rs | Telegram Bot API、身分與話題檢查、訊息格式 |
| src/hub.rs | 主迴圈、任務佇列與共用狀態 |
| src/hub/incoming.rs | 手機來的訊息、指令、圖片與按鈕 |
| src/hub/conversations.rs | 新對話、歷史選單，與桌面 App 同步 |
| src/hub/questions.rs | 授權與提問 |
| src/hub/results.rs | 收件確認、進度、結果和重送 |
| src/hub/status.rs | 狀態、額度與 hook 檢查 |
| src/store.rs、schema.sql | SQLite |
| src/agents.rs | 執行 Codex 與 Claude Code，讀取歷史 |
| src/ask.rs、notify.rs、watch.rs、hook.sh | 電腦端授權、完成通知與 hook |
| src/danger.rs | 判斷哪些動作需要留意 |
| src/live.rs、plugin/ | 把訊息送進開著的 Claude 對話 |
| src/drawing.rs、drawing.css | 把 Claude App 畫的圖變成圖片 |
| src/images.rs | 圖片收發與可傳送範圍檢查 |

圖示由 assets/ 的 SVG 產生，修改後執行 `bash scripts/icons.sh`。

## 擴充其他 AI

目前只支援 Claude Code 與 Codex。選單和設定頁已留「更多 AI（規劃中）」的位置，尚無功能。加入新的 AI 時需要改：

1. ai.rs 的 `ALL`：名稱與圖示。選單的狀態列和訊息中的稱呼會跟著出現。
2. telegram.rs 的 `Agents`、`Binding`：是否啟用，以及話題 ID。要為既有設定檔的新欄位提供預設值。
3. service.rs 建立話題的名單、hub.rs 的話題圖示與常用按鈕。
4. agents.rs：執行任務、接續對話、停止及讀取歷史。這是主要工作。
5. notify.rs、hook.sh：該工具若有 hook，才能支援電腦完成通知與授權。
6. ui/index.html、setup.js 的勾選項目，以及 tests.rs 的模擬 CLI。

## 平台

| 平台 | 支援狀態 |
| --- | --- |
| macOS Apple Silicon | 已完成本機建置、臨時簽章及 WebView 教學測試。使用 Keychain、系統 WebKit 和 LaunchAgent |
| macOS Intel | 需在對應工具鏈和硬體重新驗證 |
| Windows | 已配置 Windows 憑證後端及 ICO。需驗證 WebView2、CLI 路徑、登入自啟及中止子程序樹，未交付安裝包 |
| Linux 終端機 | 提供 amd64、arm64 單一檔案。已在 Debian 12（arm64）用模擬的 Telegram 驗證設定、配對、對話、授權、重開機與登出。尚未用真的 Bot 驗證 |
| Linux 桌面 | 提供 `.deb`。已在 Ubuntu 22.04、24.04 容器（arm64、Xfce 面板）驗證安裝、設定視窗、托盤選單、鑰匙圈存取和自啟設定。尚未在實機連線 Telegram，也未測 GNOME。沒有閒置偵測，Codex 的授權會先問手機。不會把訊息直接送進開著的 Claude 對話 |

系統 WebView、托盤與系統憑證庫仍屬平台元件。無法只由二進位大小推算常駐記憶體，尚未做同條件的新版與舊版記憶體測試。

參考 [Tauri 系統托盤](https://v2.tauri.app/learn/system-tray/)、[登入啟動](https://v2.tauri.app/plugin/autostart/)、[各平台依賴](https://v2.tauri.app/start/prerequisites/)、[Keyring](https://docs.rs/keyring/3.6.3/keyring/)。
