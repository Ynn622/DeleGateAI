# DeleGateAI 安裝與連線

適用於 0.10.1 Rust + Tauri 2 開發預覽。每位使用者使用自己的 Mac、新 Bot 和 AI 帳號。先保留目前使用的其他 Telegram 服務，避免兩套服務搶收同一個 Bot 的更新。

## 1. 準備 Mac

- 建置目標為 macOS 13 以上。現階段在 Apple Silicon 上編譯驗證，Intel 和較舊 macOS 尚未實機驗證。
- 使用本機已建好的 App 時，先把 DeleGateAI.app 放到「應用程式」資料夾再開啟。登入自啟會記住 App 的位置，之後搬動要重新勾選。使用者自己建置時才需要下面兩項開發工具。
- 從原始碼建置，先安裝 Xcode Command Line Tools，可執行 `xcode-select --install`。
- 依 [Rust 官方安裝說明](https://www.rust-lang.org/tools/install) 安裝 stable 工具鏈。重新開啟終端機，確認 `rustc --version` 和 `cargo --version` 可用。專案使用 Cargo.lock，不需要 npm install、Tauri CLI 或 Swift。第一次建置需要網路及數 GB 可用空間。
- 只需安裝並登入要使用的工具。參考 [Codex CLI](https://developers.openai.com/codex/cli/) 或 [Claude Code](https://code.claude.com/docs/en/setup)。在終端機執行 `codex` 或 `claude`，使用各自的官方流程登入。先在測試資料夾各確認一次可以正常使用，再退出。請自行確認選用帳號的訂閱或 API 用量設定。
- 選單列啟動時依序搜尋 /opt/homebrew/bin、/usr/local/bin、~/.local/bin、/usr/bin、/bin、/usr/sbin 和 /sbin。只在互動式 shell 裡設定的別名、nvm 或環境變數不一定可用。請將可執行檔安裝在上述可搜尋路徑。
- 建議先執行 `mkdir -p "$HOME/Projects/HubDemo"`，用空資料夾做測試。

## 用 Homebrew 安裝

~~~bash
brew tap ynn622/delegateai https://github.com/Ynn622/DeleGateAI
brew trust ynn622/delegateai
brew install delegateai
delegateai
~~~

- 下載的是 GitHub Actions 依標籤建置的 App，同時支援 Apple Silicon 與 Intel，不需要 Rust 或 Xcode。
- `brew trust` 表示你信任這個來源。Homebrew 對非官方來源都要求這一步。
- App 沒有 Apple 公證。更新後第一次打開，macOS 可能再問一次能否取用鑰匙圈。
- 更新：`brew upgrade delegateai`，再從選單結束 App 並重新打開。
- 移除：先在選單取消「登入時自動啟動」並結束 App，再執行 `brew uninstall delegateai`。
- 已經從原始碼安裝過的人，請先結束並移走「應用程式」裡的 DeleGateAI，兩份不能同時執行。

## 升級

等任務結束後退出舊版，用新版取代「應用程式」裡的 App 再開啟，不用重新配對。請勿同時執行兩個版本。

0.9.11 以前留下的資料不再自動轉換。請退出 App，把 `~/Library/Application Support/TelegramAIHub/` 移到別處備份，再重新配對。備份含私人資料，不要隨原始碼分享。

## 2. 從原始碼安裝

解壓縮原始碼，打開終端機，輸入 cd 和一個空格，把含 README.md 的 DeleGateAI 資料夾拖入終端機，再按 Return。若放在預設位置，可直接使用以下第一行。

~~~bash
cd "$HOME/Projects/DeleGateAI"
bash scripts/doctor.sh
bash scripts/install.sh
open "/Applications/DeleGateAI.app"
~~~

安裝腳本在目前使用者的應用程式目錄建立 App，不需要 sudo。已有同名 App 時會停止。選單列出現 **門形圖示** 即代表 App 已啟動，平常不會有 Dock 圖示。Hub 本身不啟動 Node.js。所選的 AI CLI 仍需保留，若使用 npm 安裝 Codex，請保留該 CLI 需要的 Node.js。

此版本使用本機臨時簽章，沒有 Developer ID 簽署或 Apple 公證。提供別人測試時請分享原始碼並讓對方自行檢視、建置。不要關閉 Gatekeeper。若要公開發行預先建置的版本，應先完成發行簽署、公證、授權條款與跨機驗證。

## 3. 在 Telegram 建立專用 Bot

初次開啟會自動顯示六步教學。已有設定時，點選單列的 門形圖示 →「Bot 與連線」→「建立 Bot 與配對教學」可隨時再看。以下示範畫面使用虛構帳號與無效的配對碼。

### 第一步　建立 Bot

點「開啟 @BotFather」前往官方 [BotFather](https://t.me/BotFather)。傳送 `/newbot`，依序輸入顯示名稱、唯一且以 bot 結尾的帳號。保留 BotFather 的回覆。[Telegram 建立 Bot 教學](https://core.telegram.org/bots/tutorial)

![建立 Telegram Bot](images/step-0.png)

### 第二步　開啟私聊話題

在 @BotFather 聊天室按 **Open App** 開啟 Mini App，選你的 Bot → **Bot Settings** → **Threads Settings**。若找不到 Threads Settings，請確認是從 Open App 開啟的 Mini App，不是聊天室裡的按鈕。

- **Threaded Mode** 要開啟，圓點在右側，底色為藍色。
- **Disallow users to create new threads** 建議開啟，讓 Hub 管理話題。保持關閉也能配對。
- **Sidebar Mode** 可依喜好設定，不影響助理分流。

![啟用話題](images/step-1.png)

### 第三步　選擇 AI 助理

在 Mac 勾選 Codex、Claude Code 或兩者，至少選一個。Claude 話題只接 Claude Code。之後等任務結束，點 門形圖示 →「AI 助理」→「選擇 AI 助理…」→「儲存並重新連線」，無須重貼 Token。取消勾選會停止接收該話題的新任務，保留對話及話題 ID。重新勾選可沿用原話題。

![選擇 AI 助理](images/step-2.png)

### 第四步　驗證 Bot Token

回 @BotFather 傳送 `/mybots`，選你的 Bot → **API Token**。只把 Token 貼到 Mac 教學的安全欄位，按「驗證並連線」。程式檢查身分、話題模式與 Webhook 後才更新登入鑰匙圈。不要把 Token 傳給自己的 Bot 或其他人。更換 Bot 會中斷現有任務。

![驗證 Token](images/step-3.png)

### 第五步　配對你的 Telegram 帳號

1. 保持 Mac 連線，在教學按「複製配對指令」和「開啟我的 Bot」。只按 Telegram「開始」或傳送 `/start` 會收到操作提示。
2. 五分鐘內在自己的 Bot 私聊貼上整行 `/start 配對碼`。收到「已收到配對請求」後，回到 Mac。
3. 在兩分鐘內核對帳號與 Telegram ID，確認是自己剛送出的請求才按「確認配對」。拒絕或確認逾時會通知手機，且不開放操作。若配對碼已過期，在 Mac 按「重新連線」取得新指令。

![配對示例，請使用自己 Mac 產生的指令](images/step-4.png)

![本機核對 Telegram 帳號](images/step-5.png)

### 第六步　確認話題

成功後 Bot 會回覆已啟用的助理。到對應話題傳送 `/status`，再用 `/new` 開始新對話，或用 `/projects` 選專案。若收到建立話題失敗的通知，回第二步檢查設定並重新連線。已配對的帳號可用 `/start` 查詢啟用狀態。

![連線完成](images/step-6.png)

配對完成後不需要手動設定話題 ID。使用 Bot API 的 [getUpdates 長輪詢](https://core.telegram.org/bots/api#getupdates)，由 Mac 主動發出 HTTPS 連線。無須公開 Mac 的連接埠，也不用設定 Webhook。已綁定 Webhook 的 Bot 會被拒絕，程式不會刪除原設定。

## 4. 驗證兩端連線

1. 進入任一已啟用的話題輸入 `/status`。有回覆表示 Telegram 到 Mac 的連線正常，尚不能證明模型登入成功。
2. 輸入 `/new`，挑選 HubDemo，送出「只回覆 HUB-OK，不要讀寫檔案或執行指令」。確認結果在原話題。
3. 若有勾選另一位助理，在另一個話題重複測試。實際模型請求會依所用帳號計費或消耗額度。
4. 回到原話題，用 Telegram 回覆第一則結果。用 `/current` 檢查專案，再用 `/history` 試選已結束的本機對話。選取後第一次提問才會真正呼叫 CLI 恢復。
5. 想看進度可用 `/settings` 開啟精簡進度。進度卡完成後會嘗試移除，最終答案另發一則，長文會分段。執行期間若需授權，請檢查專案、指令及影響後再按「允許一次」。拒絕或逾時不會自動核准。

**接續規則**　每個話題獨立。A、B 同時執行，若 B 先完成而 A 最後送出結果，直接傳訊息會接續 A。回覆 B 的舊結果則接續 B。進度、選單及授權通知不算最新對話。回覆歷史訊息會使用該對話目前狀態，不會倒轉檔案。

## 5. 長駐與資料保護

- 完成測試後，從選單勾選「登入時自動啟動」。若 macOS 要求確認，到「系統設定 → 一般 → 登入項目與延伸功能」檢查。這是在登入帳號後啟動。睡眠、關機或網路中斷時無法即時執行。恢復連線後，超過 10 分鐘的訊息不會自動執行，手機會收到附「仍要執行」按鈕的通知，24 小時內按下才開始。`/new` 這類指令請重新傳送。App 重新啟動而中斷的任務也是如此，按下前先確認已經做到哪裡。
- 暫停新任務不會停止已排隊或執行中的任務。暫停為當次服務狀態。重新連線、結束或更換 Bot 可能中斷任務，請先用 `/stop` 查閱。每次執行上限一小時，停止不會復原已修改的檔案。
- 每個 Session 依序執行。不同 Session 可並行，同一目錄同時有任務時需再確認。請先結束 Mac 上對同一 Session 的操作，避免桌面和手機同時修改。無法可靠偵測其他程式開啟的所有工作。
- Token 存在登入鑰匙圈的 TelegramAIHub 項目。配對資訊、Session 映射、待處理提示及待傳送結果在 `~/Library/Application Support/TelegramAIHub/`。SQLite 本身沒有額外加密。正常完成後清除任務提示並在投遞後移除暫存結果。過期或中斷而未執行的任務，提示最多保留 24 小時。原生 CLI 及 Telegram 各自保留紀錄。
- Telegram 會收到提問、結果、專案名稱、查詢到的部分歷史標題和必要授權內容。遮蔽常見憑證格式無法涵蓋所有機密。請勿傳送金鑰或機密文件。AI 沿用本機可用權限，Hub 不提供額外檔案系統隔離。請只使用可信專案並保留原生授權檢查。
- Bot Token 疑似外洩時立即在 BotFather 撤銷並換發。若 Telegram 帳號失去控制，先在 Mac 結束 App，再處理帳號安全及重新配對。

### 電腦跑完也通知 Telegram

連線後預設開啟。程式會在已勾選助理的使用者設定附加 Stop 與 PermissionRequest hook，兩者都只呼叫資料目錄的 `telegram-ai-hub.sh`，不更動其他工具的項目，原檔另存為 `.telegramaihub.bak`。勾選 Claude Code 時，還會用 `claude plugin` 指令安裝 `telegram-ai-hub` 外掛，讓 Telegram 的訊息直接進開著的對話（目前限 macOS）。還需要你操作：

1. 開啟終端機，輸入 `codex`，按 Return。只用 Claude Code 時略過這步。
   - 看到「Hooks need review」時，選「Review hooks」檢查，或選「Trust all and continue」。我們的項目含有 `telegram-ai-hub.sh`。若顯示不只一個新 hook，請先檢查再信任。
   - 沒看到提示時，在 Codex 輸入 `/hooks` 檢查。未信任前 Codex 不會送出通知。
2. 完全結束電腦上的 Codex、Claude 再重新打開，終端機裡的 `claude` 也一樣。
3. 在電腦上傳一句「只回覆 OK」，約 10 秒後到手機對應話題確認通知。直接回覆該則通知，就能從手機接續。

不想收通知時，在選單的「通知與授權」取消勾選「電腦跑完也通知 Telegram」。程式會移除 hook 與外掛並記住選擇，重新連線也不會再開啟。

![完成通知設定步驟](images/step-8.png)

每次回答結束都會通知，包括簡短問答。通知含專案名稱和完整回答，太長時分成幾則。Hub 未開啟時事件先留在資料目錄的 `inbox`，超過一小時的不再傳送。取消勾選會移除 hook 及未傳送的事件。

### 圖片

在話題中傳送照片並加上說明，就會連同圖片交給 AI。一次傳多張會合併成同一個任務，沒有寫說明時會請 AI 直接看圖。單張上限約 3.5 MB，請用「照片」方式傳送，Telegram 會自動壓縮。

AI 回答提到專案資料夾內的 PNG、JPG、WebP 或 GIF 時，圖片會接在回答後傳到手機，每次最多 10 張。Codex 自己產生的圖片也會傳送。專案以外的圖片不會傳。直接在電腦上完成的回答，只傳 30 分鐘內有變動的圖片。收到的圖片存放在資料目錄的 `images`，重新連線時清除超過 7 天的檔案。

## 6. 故障排除

| 現象 | 處理方式 |
| --- | --- |
| 選單列找不到 門形圖示 | 圖示太多時 macOS 可能沒有空間顯示它，關掉幾個選單列工具即可。再點一次 App 可以打開設定視窗，但暫停、重新連線和結束 App 只能從 門形圖示操作 |
| 找不到 CLI，或只有終端機能執行 | 在專案執行 bash scripts/doctor.sh。確認工具實體路徑與 GUI 能繼承的登入設定 |
| 找不到 cargo 或 rustc | 完成 Rust stable 安裝後重開終端機。若已有本機專用工具鏈，請使用專案 scripts 內的腳本 |
| /start 沒有回覆 | 確認 Mac 已驗證 Token、正在等待配對或已連線，且私聊的是同一個 Bot。若等待逾時請重新連線 |
| Bot 顯示 Deleted Account，或 App 提示 Telegram 不接受 Token | 先到 BotFather 用 `/mybots` 核對 API Token。Token 正確仍被拒絕時，Bot 可能已被 Telegram 停用，可詢問 @BotSupport，或建立新 Bot 後點 門形圖示 →「Bot 與連線」→「設定新 Bot Token…」重新配對 |
| Bot 回覆「這裡不是已啟用的助理話題」 | 改到 Codex 或 Claude 話題傳送。其他話題的訊息不會執行 |
| 電腦跑完沒收到通知 | 先傳 `/status` 確認已連線，再檢查選單已勾選。Codex 請用 `/hooks` 確認已信任新增的 Stop 項目，並重開對話 |
| 沒有話題或配對逾時 | 確認是正確的新 Bot，已啟用私聊話題。按重新連線，再使用新配對碼 |
| 409 收件衝突 | 檢查同一 Token 是否被其他服務收件。不要將舊 Bot Token 貼進來 |
| Codex 回覆「已送到電腦」 | 由電腦上的 Codex 執行，完成後會通知。信任授權 hook 後，授權也會傳到手機；停止仍要在電腦操作 |
| 收不到電腦上的授權 | 在 Codex 輸入 /hooks 檢查信任狀態，再到選單的「通知與授權」確認「電腦的授權也能在 Telegram 按」已勾選。正在使用電腦時，Codex 只在電腦上詢問 |
| Claude 回覆「已排隊」 | 電腦上的 Claude 還在處理同一個對話，完成後會自動執行，也可按「不等了，直接執行」 |
| Codex 回覆註明「另開分支接續」 | 電腦的 Codex App 正開著原對話，但無法把訊息送進去，或完成通知未開啟。分支保留先前內容，但手機的新內容不會出現在原對話 |
| macOS 詢問是否允許 DeleGateAI 取用「文件」檔案夾 | Codex 的 /new 對話放在「文件/Codex」，與 Codex 桌面版相同，請按允許。沒有允許時改放 ~/TelegramAIHub |
| 用 /new 開的 Claude 對話沒有出現在桌面版 | 桌面版要開著。正在使用 Claude 時不會打斷，等切到其他 App，或電腦閒置 10 秒後才匯入。每個對話只匯入一次，刪除後不會再出現，桌面版之後也會清掉它的檔案。在電腦上傳第一則訊息之前，手機的訊息仍在背景執行 |
| 從 Telegram 傳訊息時，Claude 桌面版自己切換對話 | 正常。桌面版要打開該對話才能接收訊息。Claude 沒開，或對話已封存、不在側邊欄時，改在背景接續 |
| Telegram 傳的訊息沒出現在開著的 Claude 對話 | 確認選單「通知與授權」裡的「電腦跑完也通知 Telegram」已勾選，再完全結束並重新打開 Claude。若顯示「無法更新 Claude 外掛」，請確認終端機能執行 claude |
| 話題裡沒有常用按鈕 | 點輸入框旁的鍵盤圖示展開，或傳送 /help 重新顯示 |
| /history 看不到某個對話 | 已刪除或封存的對話不會列出，Claude 桌面版可先取消封存。確認同一 Mac 使用者、CLI 帳號和本機目錄。索引只列近期可辨識項目，雲端對話或不同格式可能無法使用 |
| 無法取得結果 | 在相同資料夾直接測試 CLI 登入及權限，確認工作已停止。切勿直接重送可能有副作用的要求 |
| 誤刪話題或需要重新配對 | 退出 App，備份並移出資料目錄內對應 Bot 數字 ID 的 JSON 和 SQLite 檔，重開後重新配對。新建話題不會自動承接舊訊息映射 |

更新時結束舊版，將舊 App 移到其他位置備份後重新安裝。移除時先取消登入啟動、退出並移除 App。若確定不再使用，可另行移除鑰匙圈項目和本機資料目錄。這會讓舊訊息無法再對應原 Session，並不會刪除 Telegram 或 CLI 裡的對話。


## 7. 其他平台

這個版本只提供已在 Apple Silicon 建置的 macOS App。Windows、Linux 尚未實機驗收。若要協助開發，先依 [Tauri 2 官方環境需求](https://v2.tauri.app/start/prerequisites/) 安裝平台工具。Windows 需要 Microsoft C++ Build Tools 和 WebView2，Linux 需要 WebKitGTK、托盤與 Secret Service 等桌面環境元件。安裝 Rust 與所選的 CLI 後，在專案根目錄測試下列命令。

~~~text
cargo test --release --locked --manifest-path src-tauri/Cargo.toml --target-dir .local/target
cargo run --release --locked --manifest-path src-tauri/Cargo.toml --target-dir .local/target --bin telegram-ai-hub
~~~

請先使用測試帳號與無敏感資料的工作目錄。完整支援清單見 [架構與平台狀態](ARCHITECTURE.md)。
