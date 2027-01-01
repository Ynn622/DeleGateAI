# 開發說明

給想從原始碼安裝或修改程式的人。一般使用請看 [安裝與連線](INSTALL.md)。

## 從原始碼安裝

1. 安裝 Xcode Command Line Tools：`xcode-select --install`
2. 安裝 [Rust](https://www.rust-lang.org/tools/install) stable。第一次建置需要網路和數 GB 空間，不需要 Node.js。
3. 下載並安裝：

~~~bash
git clone https://github.com/Ynn622/DeleGateAI
cd DeleGateAI
bash scripts/install.sh
open /Applications/DeleGateAI.app
~~~

`install.sh` 會先檢查工具、跑測試，再安裝到「應用程式」，不需要 sudo。已有同名 App 時會停止，請先結束舊版並移走。用 Homebrew 裝過的人請先移除，兩份不能同時執行。

## 測試與建置

在專案根目錄執行。首次須能從 crates.io 下載 Cargo.lock 所列套件，後續可在套件備妥後設 CARGO_NET_OFFLINE=true。腳本會使用專案 .local 的 Cargo 快取、建置產物與測試暫存。若本機已有專案專用 Rust 工具鏈則優先使用。

~~~bash
bash scripts/doctor.sh
bash scripts/test.sh
bash scripts/test.sh --ui
bash scripts/build.sh
bash scripts/package.sh
bash scripts/deb.sh        # 只能在 Linux 執行
bash scripts/test.sh --terminal
bash scripts/terminal.sh   # 只能在 Linux 執行
~~~

- 測試使用暫存資料庫、模擬 Bot 和模擬 CLI，不會連到 Telegram，也不會呼叫 AI。
- --ui 需要圖形桌面。以獨立的 Tauri 範例載入正式設定頁，使用假帳號驗證空選取會被阻擋，再單選 Codex 完成六步和本機授權確認，檢查是否超出視窗。macOS 可指定 HUB_PREVIEW_DIR 為已建立的絕對測試目錄以取得 TIFF 畫面。請勿以真實 Token 測試示例。
- build.sh 在 macOS 產生臨時簽章的 App，列印路徑。若要讓鑰匙圈授權在改版後繼續有效，把自己憑證的代號（`security find-identity -v -p codesigning` 列出的 40 碼）寫進 .local/sign-identity。這樣簽出的 App 會帶有憑證上的 Email，不要直接分享。install.sh 會先執行檢查及測試，預設安裝到 /Applications，已有同名 App 便停止。使用 HUB_INSTALL_DIR 可指定隔離安裝位置。
- deb.sh 產生 `dist/delegateai_<版本>_<架構>.deb`。所需套件見 `.github/workflows/linux.yml`。沒有螢幕的環境用 `xvfb-run -a dbus-run-session -- bash scripts/test.sh --ui` 測設定視窗。
- terminal.sh 產生終端機版：不含 Tauri（Cargo 功能 `terminal`），以 musl 連結成單一檔案，需要 `musl-tools`。測試時可用環境變數 `HUB_TEST_API` 編譯出連到模擬 Telegram 的版本，不要拿來發行。
- package.sh 從明確檔案清單產生 dist 原始碼壓縮檔，包含 Cargo.lock、圖示、測試和教學，不包含 .local、編譯工具鏈、舊版 App 或個人執行資料。

## 發行新版

1. 更新版本號（`src-tauri` 的 `Cargo.toml`、`Cargo.lock`、`tauri.conf.json`、`Info.plist`）和 [版本紀錄](CHANGELOG.md)。
2. 推送標籤，例如 `git push origin v0.12.0`。GitHub Actions 會測試、建置並上傳檔案。
3. 把 `SHA256.txt` 的值填進 `Formula/delegateai.rb`，推送後會在乾淨的 Mac 上自動試裝。

## 仍待驗收

- [ ] 使用專用 Bot 確認 /start 提示、配對通知、單選與重新啟用話題、按鈕、授權逾時及長文投遞。
- [ ] Codex 與 Claude Code 各從電腦建立對話，在手機接續，再回到電腦核對。確認所用帳號與計費方式。
- [ ] 開啟完成通知，在 Codex 用 /hooks 信任新項目後，確認桌面與終端機的回合都能通知且不重複。
- [ ] 測試升級後的真實鑰匙圈讀取、登入自啟、網路中斷與睡眠喚醒。
- [ ] 依平台驗證停止任務、子程序回收與打包。確定依賴授權及正式簽章。

參考 [Codex App Server](https://developers.openai.com/codex/app-server/)、[Claude Code CLI](https://code.claude.com/docs/en/cli-reference)、[Telegram Bot API](https://core.telegram.org/bots/api)。

