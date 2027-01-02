use crate::{
    hub::{Hub, DISABLED},
    notify,
    store::Store,
    telegram::{now, refusal, Agents, Api, Binding, Offline, Told},
};
use anyhow::{ensure, Result};
use serde::Serialize;
use serde_json::{json, Value};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicI64, Ordering},
        Arc, Mutex,
    },
    time::Duration,
};
use tokio::sync::oneshot;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

#[derive(Default, Clone, Serialize)]
pub struct View {
    pub agents: Agents,
    pub phase: String,
    pub status: String,
    pub bot: String,
    pub code: String,
    /// Opens the Bot, where one tap sends the code.
    pub link: String,
    pub user: String,
    pub owner: String,
    pub challenge: String,
    pub count: usize,
    pub page: u8,
    pub revision: u64,
    pub notify: bool,
}
type Confirm = Option<(String, oneshot::Sender<bool>)>;
#[derive(Clone, Default)]
pub struct Ui {
    pub view: Arc<Mutex<View>>,
    /// When a pause ended. What was sent before that only runs if the user says so.
    resumed: Arc<AtomicI64>,
    confirm: Arc<Mutex<Confirm>>,
}
impl Ui {
    pub fn get(&self) -> View {
        self.view.lock().unwrap().clone()
    }
    pub fn status(&self, msg: &str) {
        self.view.lock().unwrap().status = msg.into()
    }
    pub fn count(&self, n: usize) {
        self.view.lock().unwrap().count = n
    }
    pub fn notify(&self, on: bool) {
        let mut v = self.view.lock().unwrap();
        v.notify = on;
        v.revision += 1
    }
    #[cfg(feature = "desktop")]
    pub fn page(&self, n: u8) {
        let mut v = self.view.lock().unwrap();
        v.page = n;
        v.revision += 1
    }
    pub fn update(&self, phase: &str, msg: &str, page: u8, edit: impl FnOnce(&mut View)) {
        let mut v = self.view.lock().unwrap();
        *v = View {
            phase: phase.into(),
            status: msg.into(),
            page,
            revision: v.revision + 1,
            bot: v.bot.clone(),
            agents: v.agents,
            notify: v.notify,
            ..View::default()
        };
        edit(&mut v)
    }
    pub fn approve(&self, key: &str, ok: bool) {
        let mut confirm = self.confirm.lock().unwrap();
        if confirm.as_ref().is_some_and(|(id, _)| id == key) {
            if let Some((_, tx)) = confirm.take() {
                let _ = tx.send(ok);
            }
        }
    }
    pub fn clear(&self) {
        self.confirm.lock().unwrap().take();
    }
    pub fn resumed(&self) -> i64 {
        self.resumed.load(Ordering::Relaxed)
    }
    #[cfg(any(feature = "desktop", test))]
    pub fn resume(&self) {
        self.resumed.store(now(), Ordering::Relaxed)
    }
    async fn verify_owner(&self, user: &Value) -> Option<bool> {
        let (tx, rx) = oneshot::channel();
        let challenge = Uuid::new_v4().to_string();
        *self.confirm.lock().unwrap() = Some((challenge.clone(), tx));
        self.update("confirm", "請確認帳號", 4, |v| {
            v.challenge = challenge;
            v.owner = user["id"].to_string();
            v.user = user["username"]
                .as_str()
                .or(user["first_name"].as_str())
                .unwrap_or_default()
                .to_string();
        });
        let approved = tokio::time::timeout(Duration::from_secs(120), rx)
            .await
            .ok()
            .and_then(Result::ok);
        self.confirm.lock().unwrap().take();
        approved
    }
}
/// Claude's settings folder.
pub fn claude_home() -> PathBuf {
    notify::claude_sessions().with_file_name("")
}
/// Where the plugin for open Claude conversations is kept.
pub fn plugin() -> PathBuf {
    home().join("claude-plugin")
}
#[cfg(feature = "desktop")]
mod secret {
    use super::*;
    fn entry() -> Result<keyring::Entry> {
        Ok(keyring::Entry::new("TelegramAIHub", "TelegramBot")?)
    }
    pub fn token() -> Result<Option<String>> {
        match entry()?.get_password() {
            Ok(token) => Ok(Some(token)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(e.into()),
        }
    }
    pub fn save_token(token: &str) -> Result<()> {
        Ok(entry()?.set_password(token)?)
    }
}
/// Computers without a desktop have no keyring, so a file only the user can read.
#[cfg(not(feature = "desktop"))]
mod secret {
    use super::*;
    use std::io::{ErrorKind, Write};
    fn file() -> PathBuf {
        home().join("token")
    }
    pub fn token() -> Result<Option<String>> {
        match fs::read_to_string(file()) {
            Ok(token) => Ok(Some(token.trim().into())),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e.into()),
        }
    }
    pub fn save_token(token: &str) -> Result<()> {
        // Created with mode 0600, and replaced as a whole.
        let mut tmp = tempfile::NamedTempFile::new_in(home())?;
        tmp.write_all(token.as_bytes())?;
        tmp.as_file().sync_all()?;
        tmp.persist(file())?;
        Ok(())
    }
    pub fn forget_token() -> Result<()> {
        match fs::remove_file(file()) {
            Err(e) if e.kind() != ErrorKind::NotFound => Err(e.into()),
            _ => Ok(()),
        }
    }
}
pub use secret::*;
pub fn home() -> PathBuf {
    dirs::data_dir()
        .expect("data directory")
        .join("TelegramAIHub")
}
pub fn inbox() -> PathBuf {
    home().join("inbox")
}
pub fn quiet_file() -> PathBuf {
    home().join("quiet")
}
/// Let messages arrive without a sound for a while. 0 ends that.
pub fn set_quiet(minutes: i64) -> Result<()> {
    let until = if minutes > 0 { now() + minutes * 60 } else { 0 };
    Ok(fs::write(quiet_file(), until.to_string())?)
}
/// When that ends, such as 15:30.
pub fn quiet_until() -> Option<String> {
    let until = crate::telegram::quiet(&quiet_file())?;
    crate::store::time_of_day(until)
}
pub fn account(m: &Value, command: &str) -> bool {
    m["chat"]["type"] == "private"
        && m["from"]["id"]
            .as_i64()
            .is_some_and(|id| id > 0 && m["chat"]["id"] == id)
        && m["text"] == command
}
fn save(path: &Path, b: &Binding) -> Result<()> {
    let mut tmp = tempfile::NamedTempFile::new_in(path.parent().unwrap())?;
    serde_json::to_writer(tmp.as_file_mut(), b)?;
    tmp.as_file().sync_all()?;
    tmp.persist(path)?;
    Ok(())
}
pub(crate) async fn pair(
    api: &Api,
    ui: &Ui,
    path: &Path,
    selected: Option<Agents>,
) -> Result<Binding> {
    let mut b: Binding = if path.exists() {
        serde_json::from_slice(&fs::read(path)?)?
    } else {
        Binding::default()
    };
    if let Some(selection) = selected {
        ensure!(selection.valid(), Told("至少選擇一個 AI 話題"));
        b.agents = selection;
        save(path, &b)?;
    }
    ensure!(b.agents.valid(), Told("未選取 AI 話題"));
    ui.view.lock().unwrap().agents = b.agents;
    let pairing = b.owner == 0;
    if pairing {
        let secret = Uuid::new_v4().simple();
        let code = format!("/start {secret}");
        ui.update("pair", "等待配對", 4, |v| {
            v.code = code.clone();
            v.link = format!("https://t.me/{}?start={secret}", v.bot);
        });
        let deadline = now() + 300;
        let mut offset = 0;
        'pair: loop {
            ensure!(now() < deadline, Told("配對逾時，請重新連線"));
            let updates = match api.updates(offset).await {
                Ok(u) => u,
                Err(e) if e.is::<Offline>() => {
                    tokio::time::sleep(Duration::from_secs(2)).await;
                    continue;
                }
                Err(e) => return Err(e),
            };
            for u in updates {
                offset = u["update_id"].as_i64().unwrap_or(offset) + 1;
                let m = &u["message"];
                let Some(text) = m["text"].as_str().map(str::trim) else {
                    continue;
                };
                if !account(m, m["text"].as_str().unwrap_or("")) || now() >= deadline {
                    continue;
                }
                let chat = m["chat"]["id"].as_i64().unwrap();
                if text == "/start" {
                    api.notice(chat,"👋 請從電腦上的 DeleGateAI 複製整行 /start 配對指令，再傳送給我。不要傳 Bot Token。").await;
                    continue;
                }
                if !text.starts_with("/start ") {
                    continue;
                }
                if text != code {
                    api.notice(chat, "配對碼無效或已過期。請使用電腦目前顯示的完整指令。")
                        .await;
                    continue;
                }
                let notice = api.notice(
                    chat,
                    "⏳ 已收到配對請求。請在 2 分鐘內回到電腦核對帳號並確認。",
                );
                let (approved, _) = tokio::join!(ui.verify_owner(&m["from"]), notice);
                if approved != Some(true) {
                    let reason = if approved.is_none() {
                        "配對逾時，未開放存取。請在電腦重新連線再試。"
                    } else {
                        "電腦已拒絕配對，未開放存取。"
                    };
                    api.notice(chat, reason).await;
                    anyhow::bail!(Told(reason))
                }
                b.owner = m["chat"]["id"].as_i64().unwrap();
                b.offset = offset;
                save(path, &b)?;
                break 'pair;
            }
        }
    }
    ensure!(b.owner > 0, Told("配對記錄異常"));
    let result = ensure_topics(api, path, &mut b).await;
    if pairing {
        if result.is_ok() {
            api.notice(
                b.owner,
                &format!(
                    "✅ 配對成功。已啟用 {}。請進入對應話題，輸入 /new 開始。",
                    b.agents.names()
                ),
            )
            .await;
        } else {
            api.notice(
                b.owner,
                "帳號已確認，但建立話題失敗。請檢查 Threaded Mode，再從電腦重新連線。",
            )
            .await;
        }
    }
    result?;
    Ok(b)
}
async fn ensure_topics(api: &Api, path: &Path, b: &mut Binding) -> Result<()> {
    for (ai, name) in [("codex", "Codex"), ("claude", "Claude")] {
        if !b.agents.enabled(ai) {
            continue;
        }
        if b.topic(ai) > 0 {
            continue;
        }
        let result = api
            .call("createForumTopic", json!({"chat_id":b.owner,"name":name}))
            .await?;
        let n = result["message_thread_id"]
            .as_i64()
            .filter(|x| *x > 0)
            .ok_or_else(|| Told("建立話題失敗"))?;
        if ai == "codex" {
            b.codex = n
        } else {
            b.claude = n
        }
        save(path, &b)?;
        let _ = api
            .send(
                &b,
                ai,
                &format!("{name} 已連線。請用 /new 建立對話，或 /history 接續。"),
                vec![],
            )
            .await;
    }
    ensure!(b.codex != b.claude, Told("兩個話題不能相同"));
    Ok(())
}
async fn serve(ui: Ui, token: String, replace: bool, selected: Option<Agents>) -> Result<()> {
    let mut api = Api::new(&token)?;
    api.quiet = quiet_file();
    let mut wait = 1;
    let bot = loop {
        match api.check().await {
            Ok(b) => break b,
            Err(e) if e.is::<Offline>() => {
                ui.status("無法連線，等待網路恢復");
                tokio::time::sleep(Duration::from_secs(wait)).await;
                wait = (wait * 2).min(60);
            }
            Err(e) => return Err(e),
        }
    };
    if replace {
        save_token(&token).map_err(|_| {
            Told(if cfg!(feature = "desktop") {
                "無法更新系統憑證庫，請先解鎖"
            } else {
                "無法儲存 Token，請檢查資料夾權限"
            })
        })?
    }
    let id = bot["id"].as_i64().unwrap();
    let username = bot["username"].as_str().unwrap();
    ui.update("checking", "已驗證 Bot，正在準備話題", 3, |v| {
        v.bot = username.to_string()
    });
    let b = pair(&api, &ui, &home().join(format!("{id}.json")), selected).await?;
    let db = Store::open(&home().join(format!("{}-{}.sqlite", id, b.owner)))?;
    let root = dirs::home_dir().unwrap().join("Projects");
    fs::create_dir_all(&root)?;
    let agents = b.agents;
    let mut hub = Hub::new(db, api.clone(), b, root, ui.clone());
    hub.inbox = inbox();
    hub.chats = dirs::home_dir().unwrap().join("TelegramAIHub");
    hub.codex = dirs::home_dir().unwrap().join("Documents/Codex");
    let failed = notify::ensure_default(&hub.inbox, agents);
    ui.notify(notify::enabled());
    if notify::wanted(&hub.inbox) && notify::approvals(&hub.inbox) {
        let _ = notify::set_approvals(true, &hub.inbox);
    }
    hub.asks = notify::asks(&hub.inbox);
    hub.sessions = notify::claude_sessions();
    let _ = hub.relocate();
    hub.homes = (claude_home(), notify::codex_pictures().with_file_name(""));
    let send = home().join("send");
    if crate::live::prepare(&send).is_ok() {
        hub.live = send;
        hub.claude = crate::live::Desktop::here();
        // The first look reads everything, so take it before somebody waits for it.
        let desktop = hub.claude.clone();
        std::thread::spawn(move || desktop.notes());
    }
    hub.plugin();
    hub.check_hooks = true;
    hub.pictures = notify::codex_pictures();
    hub.images = home().join("images");
    crate::images::clean(&hub.images);
    let commands = [
        ("new", "✨ 新增對話"),
        ("projects", "📁 在專案中開新對話"),
        ("history", "🕘 歷史對話"),
        ("current", "📍 目前對話"),
        ("stop", "⏹ 停止任務"),
        ("settings", "⚙️ 顯示設定"),
        ("status", "📊 連線、用量與額度"),
        ("help", "❓ 使用說明"),
    ]
    .map(|(command, description)| json!({"command":command,"description":description}));
    let _ = api
        .call("setMyCommands", json!({"commands":commands}))
        .await;
    // Only decoration, so the connection does not depend on it.
    let _ = hub.icons().await;
    hub.all_keys().await;
    hub.well = if failed.is_empty() {
        format!("已連線 @{username}")
    } else {
        format!("已連線，但無法設定 {} 的完成通知", failed.join("、"))
    };
    ui.update("ready", &hub.well, 5, |_| {});
    hub.listen().await
}

/// What the window says about an error that ended the connection.
pub(crate) fn reason(e: &anyhow::Error) -> &'static str {
    match refusal(e).map(|r| r.code) {
        Some(401 | 404) => DISABLED,
        Some(409) => "Bot 收件衝突，請停止另一個連線",
        _ => e
            .downcast_ref::<Told>()
            .map_or("連線失敗，請檢查 Bot 權限、網路與資料目錄", |told| told.0),
    }
}
pub struct Worker {
    cancel: CancellationToken,
    thread: std::thread::JoinHandle<()>,
}
impl Worker {
    pub fn stop(self) {
        self.cancel.cancel();
        let _ = self.thread.join();
    }
    pub fn start(ui: Ui, token: String, replace: bool, selected: Option<Agents>) -> Self {
        let cancel = CancellationToken::new();
        let shutdown = cancel.clone();
        ui.clear();
        ui.update(
            "checking",
            if cfg!(feature = "desktop") {
                "正在驗證連線…若系統詢問鑰匙圈權限，請按允許。"
            } else {
                "正在驗證連線…"
            },
            3,
            |v| {
                v.bot.clear();
                if let Some(a) = selected {
                    v.agents = a
                }
            },
        );
        let thread = std::thread::spawn(move || {
            for attempt in 0..=3 {
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    let rt = tokio::runtime::Builder::new_current_thread()
                        .enable_all()
                        .build()
                        .unwrap();
                    let work = serve(ui.clone(), token.clone(), replace, selected);
                    rt.block_on(shutdown.run_until_cancelled(work))
                        .unwrap_or(Ok(()))
                }));
                if shutdown.is_cancelled() {
                    break;
                }
                match result {
                    Ok(Ok(())) => break,
                    Ok(Err(e)) => {
                        ui.update("error", reason(&e), 3, |_| {});
                        break;
                    }
                    Err(_) if attempt < 3 => {
                        ui.status("正在重新啟動服務");
                        std::thread::sleep(Duration::from_secs(1))
                    }
                    Err(_) => {
                        ui.update("error", "服務無法啟動，請重新連線", 3, |_| {});
                        break;
                    }
                }
            }
        });
        Self { cancel, thread }
    }
}
