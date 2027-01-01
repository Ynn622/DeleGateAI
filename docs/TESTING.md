# 0.10.0 開發與驗收

在專案根目錄執行。首次須能從 crates.io 下載 Cargo.lock 所列套件，後續可在套件備妥後設 CARGO_NET_OFFLINE=true。腳本會使用專案 .local 的 Cargo 快取、建置產物與測試暫存。若本機已有專案專用 Rust 工具鏈則優先使用。

~~~bash
bash scripts/doctor.sh
bash scripts/test.sh
bash scripts/test.sh --ui
bash scripts/build.sh
bash scripts/package.sh
~~~

- 測試使用暫存 SQLite、模擬 Bot 及本機模擬 CLI。涵蓋拒絕群組和陌生帳號、一次性配對、私聊話題、舊資料相容、最新訊息及明確回覆、任務排隊與取消、結果重送、授權與長文分段。0.4.1 新增選單原地翻頁、改檔授權、分支對話歷史、單則結果被拒收時不阻塞其他結果，以及話題外訊息提示。0.5.0 新增電腦端完成通知、不搶走目前對話、略過內部子代理，以及 hook 設定的加入與還原。0.7.0 新增排版訊息轉換、程式碼區塊分段，以及排版被拒時退回純文字。0.8.0 新增手機授權電腦端請求、手機回答提問、Claude 忙碌時排隊，以及 hook 失效提醒。
- --ui 需要圖形桌面。以獨立的 Tauri 範例載入正式設定頁，使用假帳號驗證空選取會被阻擋，再單選 Codex 完成六步和本機授權確認，檢查是否超出視窗。macOS 可指定 HUB_PREVIEW_DIR 為已建立的絕對測試目錄以取得 TIFF 畫面。請勿以真實 Token 測試示例。
- build.sh 在 macOS 產生臨時簽章的 App，列印路徑。若要讓鑰匙圈授權在改版後繼續有效，把自己憑證的代號（`security find-identity -v -p codesigning` 列出的 40 碼）寫進 .local/sign-identity。這樣簽出的 App 會帶有憑證上的 Email，不要直接分享。install.sh 會先執行檢查及測試，預設安裝到 /Applications，已有同名 App 便停止。使用 HUB_INSTALL_DIR 可指定隔離安裝位置。
- package.sh 從明確檔案清單產生 dist 原始碼壓縮檔，包含 Cargo.lock、圖示、測試和教學，不包含 .local、編譯工具鏈、舊版 App 或個人執行資料。

## 公開發行前仍須驗收

- [ ] 使用專用 Bot 確認 /start 提示、配對通知、單選與重新啟用話題、按鈕、授權逾時及長文投遞。
- [ ] Codex 與 Claude Code 各從電腦建立對話，在手機接續，再回到電腦核對。確認所用帳號與計費方式。
- [ ] 開啟完成通知，在 Codex 用 /hooks 信任新項目後，確認桌面與終端機的回合都能通知且不重複。
- [ ] 測試升級後的真實鑰匙圈讀取、登入自啟、網路中斷與睡眠喚醒。
- [ ] 依平台驗證停止任務、子程序回收與打包。確定開源授權、依賴授權及正式簽章後再公開發行。

參考 [Codex App Server](https://developers.openai.com/codex/app-server/)、[Claude Code CLI](https://code.claude.com/docs/en/cli-reference)、[Telegram Bot API](https://core.telegram.org/bots/api)。

