//! Connects Telegram with the assistants. Holds what is going on, and one loop that all
//! events go through. The rest is in the modules below.
mod conversations;
mod incoming;
mod questions;
mod results;
mod status;

use crate::{
    agents::{self, Bus, Event},
    ask::{self, Answer, Reply, Request, LIMIT, SHORT},
    images, live, notify,
    service::{self, Ui},
    store::{offer, scratch, Session, Store},
    telegram::{now, redact, refusal, rejected, secrets, Api, Binding, Offline, Told, PLAIN},
};
use anyhow::{ensure, Result};
use conversations::private_dir;
use questions::{Question, Source};
use serde_json::{json, Value};
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant, SystemTime},
};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

pub const DISABLED: &str =
    "Telegram 不接受此 Token。請到 @BotFather 核對；若 Bot 顯示 Deleted Account，請改用新 Bot";
/// How long a task may take to report by itself.
const RECEIPT: Duration = Duration::from_millis(1500);
/// Telegram delivers the pictures of an album within moments of each other.
const SETTLE: Duration = Duration::from_secs(2);
/// Buttons below the text field of each topic. Pressing one sends its text.
const KEYS: [(&str, &str); 4] = [
    ("✨ 新對話", "/new"),
    ("🕘 歷史對話", "/history"),
    ("⏹ 停止任務", "/stop"),
    ("📊 狀態", "/status"),
];
const LOOK: &str = "請看這張圖片。";
const HELP:&str="/new 新對話　/history 歷史對話\n/projects 在專案中開新對話\n/current 目前對話　/stop 停止任務\n/status 連線\n/settings 顯示模式　/help 操作說明";
/// Fixed button data, so closing needs no remembered state.
const CLOSE: &str = "close";
const REFRESH: &str = "refresh";
/// Before the ID of a task that did not run. Kept on disk, so it works after a restart.
const AGAIN: &str = "again";
/// Before the ID of a conversation that is no longer trusted. Without one, all of them.
const DISTRUST: &str = "ask";
/// Status lines about trouble that passes by itself.
const BROKEN: &str = "網路中斷，正在重連";
const UNSENT: &str = "結果等待重送";
const UNREAD: &str = "無法讀取電腦端的完成通知";
#[derive(Clone)]
enum Action {
    Choose(Session),
    Page(Arc<Vec<Session>>, usize, bool),
    Progress(bool),
    Stop(i64),
    Parallel(i64, Session, i64, String),
    /// Start a waiting task although the computer is still busy with its conversation.
    Now(i64),
    /// Answers to a question, by question key.
    Reply(String, Answer),
    /// Allow this, and ordinary actions of the same conversation from now on.
    Trust(String),
    /// Step and option. Several may be marked before `Next`.
    Pick(String, usize, usize),
    Next(String, usize),
}
impl Action {
    fn question(&self) -> Option<&String> {
        match self {
            Self::Reply(k, _) | Self::Trust(k) | Self::Pick(k, ..) | Self::Next(k, _) => Some(k),
            _ => None,
        }
    }
}
struct Button {
    ai: String,
    expires: Instant,
    action: Action,
}
struct Running {
    s: Session,
    cancel: CancellationToken,
    /// What it did so far, and whether the phone still has to hear about the latest.
    steps: Vec<String>,
    fresh: bool,
    /// When the progress was last shown.
    last: Option<Instant>,
    started: SystemTime,
    /// What answers, as its own ID. Empty until the program says so.
    model: String,
}
pub struct Hub {
    pub db: Store,
    api: Api,
    b: Binding,
    root: PathBuf,
    /// Conversations without a project get a folder of their own in here.
    pub chats: PathBuf,
    ui: Ui,
    buttons: HashMap<String, Button>,
    running: HashMap<i64, Running>,
    questions: HashMap<String, Question>,
    /// Conversations that may do ordinary things without asking. Never kept on disk.
    trusted: HashSet<String>,
    bus: Bus,
    events: mpsc::UnboundedReceiver<Event>,
    /// Results Telegram refuses outright. Kept on disk, tried again on reconnect.
    held: HashSet<i64>,
    next_flush: Instant,
    /// Where hooks leave turns finished on the computer. Empty means off.
    pub inbox: PathBuf,
    ended: HashMap<String, Instant>,
    /// Where hooks wait for a decision. Empty means off.
    pub asks: PathBuf,
    /// Claude Code's notes about open conversations. Empty means unknown.
    pub sessions: PathBuf,
    /// Where messages for open conversations go. Empty means off.
    pub live: PathBuf,
    pub claude: live::Desktop,
    /// Where the Codex app keeps conversations without a project. Empty means off.
    pub codex: PathBuf,
    /// Settings folders of Claude Code and Codex. Empty means unknown.
    pub homes: (PathBuf, PathBuf),
    /// Seconds since the computer was last used.
    pub idle: fn() -> f64,
    /// Conversations on the computer that are working on a message from the phone.
    remote: HashSet<String>,
    /// Messages handed to a conversation on the computer that still await its answer.
    handed: HashMap<String, Vec<(i64, String)>>,
    /// Open tasks: when they arrived, and the receipt or progress shown for them.
    receipts: HashMap<i64, (Instant, Option<i64>)>,
    waiting: HashSet<i64>,
    forced: HashSet<i64>,
    pub check_hooks: bool,
    /// The status line while all is well. Trouble that is over goes back to it.
    pub well: String,
    /// Pictures from the phone, one folder per task.
    pub images: PathBuf,
    /// Pictures Codex generated, one folder per conversation.
    pub pictures: PathBuf,
    /// Each picture of an album is its own message. All belong to the first one's task,
    /// or to none if that was not accepted.
    albums: HashMap<String, (Option<i64>, Instant)>,
    /// Tasks that wait for the rest of an album.
    settling: HashMap<i64, Instant>,
    /// Pictures already sent, by path and time of change.
    shown: HashSet<(PathBuf, Option<SystemTime>)>,
    failures: HashMap<i64, u8>,
    /// The update that failed last, and how often.
    tries: (i64, u8),
}
impl Drop for Hub {
    /// Without this folder, hooks stop waiting and the computer asks right away.
    fn drop(&mut self) {
        if !self.asks.as_os_str().is_empty() {
            let _ = std::fs::remove_dir_all(&self.asks);
        }
    }
}
/// Whether the same may work a moment later.
fn brief(e: &anyhow::Error) -> bool {
    e.is::<Offline>() || refusal(e).is_some_and(|r| r.code == 429 || r.code >= 500)
}
/// What `trouble` says. The last one fits anything else.
const TROUBLE: [&str; 4] = [
    "Telegram 拒絕傳送，請確認沒有封鎖 Bot",
    "Telegram 限制傳送頻率，稍後再試",
    "Telegram 不接受訊息，請檢查話題是否仍存在",
    "訊息處理失敗，請檢查網路與專案目錄",
];
fn trouble(e: &anyhow::Error) -> &'static str {
    TROUBLE[match refusal(e).map(|r| r.code) {
        Some(403) => 0,
        Some(429) => 1,
        Some(400) => 2,
        _ => 3,
    }]
}
impl Hub {
    pub fn new(db: Store, api: Api, b: Binding, root: PathBuf, ui: Ui) -> Self {
        let (bus, events) = mpsc::unbounded_channel();
        Self {
            db,
            api,
            b,
            chats: root.join(".chats"),
            root,
            ui,
            buttons: HashMap::new(),
            running: HashMap::new(),
            questions: HashMap::new(),
            trusted: HashSet::new(),
            bus,
            events,
            held: HashSet::new(),
            next_flush: Instant::now(),
            inbox: PathBuf::new(),
            ended: HashMap::new(),
            asks: PathBuf::new(),
            sessions: PathBuf::new(),
            live: PathBuf::new(),
            claude: live::Desktop::off(),
            codex: PathBuf::new(),
            homes: Default::default(),
            idle: ask::idle,
            remote: HashSet::new(),
            handed: HashMap::new(),
            receipts: HashMap::new(),
            waiting: HashSet::new(),
            forced: HashSet::new(),
            check_hooks: false,
            well: "已連線".into(),
            images: PathBuf::new(),
            pictures: PathBuf::new(),
            albums: HashMap::new(),
            settling: HashMap::new(),
            shown: HashSet::new(),
            failures: HashMap::new(),
            tries: (0, 0),
        }
    }
    fn button(&mut self, ai: &str, text: &str, action: Action) -> Value {
        let ttl = match action {
            Action::Parallel(..) => 120,
            _ if action.question().is_some() => LIMIT.as_secs(),
            Action::Now(_) => 3600,
            _ => 300,
        };
        let key = Uuid::new_v4().simple().to_string();
        self.buttons.insert(
            key.clone(),
            Button {
                ai: ai.into(),
                expires: Instant::now() + Duration::from_secs(ttl),
                action,
            },
        );
        json!({"text":redact(text).chars().take(60).collect::<String>(),"callback_data":key})
    }
    async fn say(&self, ai: &str, text: &str) -> Result<()> {
        self.api.send(&self.b, ai, text, vec![]).await?;
        Ok(())
    }
    /// Stop the button's spinner, and show `text` for a moment. Nothing waits for it.
    fn acknowledge(&self, q: &Value, text: &'static str) {
        let (api, id) = (self.api.clone(), q["id"].clone());
        tokio::spawn(async move {
            let v = json!({"callback_query_id":id,"text":text});
            let _ = api.call("answerCallbackQuery", v).await;
        });
    }
    #[cfg(test)]
    pub(crate) fn ui(&self) -> &Ui {
        &self.ui
    }
    #[cfg(test)]
    pub(crate) fn arrived(&mut self, id: i64, ago: Duration) {
        self.receipts.insert(id, (Instant::now() - ago, None));
    }
    /// Pretend that a task was handed to the desktop.
    #[cfg(test)]
    pub(crate) async fn hand(&mut self, id: i64, s: &Session) {
        self.begin(id, s);
        self.event(Event::End(id, "sent".into(), "已送進".into()))
            .await
            .unwrap()
    }
    /// Pretend that a task ran and was answered.
    #[cfg(test)]
    pub(crate) async fn done(&mut self, id: i64, s: &Session) {
        self.begin(id, s);
        self.event(Event::End(id, "done".into(), "好".into()))
            .await
            .unwrap()
    }
    /// Pretend that a task is running.
    #[cfg(test)]
    pub(crate) fn begin(&mut self, id: i64, s: &Session) {
        self.running.insert(
            id,
            Running {
                s: s.clone(),
                cancel: CancellationToken::new(),
                steps: vec![],
                fresh: false,
                last: None,
                started: SystemTime::now(),
                model: String::new(),
            },
        );
    }
    #[cfg(test)]
    pub(crate) async fn next_event(&mut self) -> Event {
        self.events.recv().await.unwrap()
    }
    #[cfg(test)]
    pub(crate) fn running_is_empty(&self) -> bool {
        self.running.is_empty()
    }
    #[cfg(test)]
    pub(crate) fn questions_shown(&self) -> i64 {
        self.questions.values().next().map_or(0, |q| q.mid)
    }
    /// Frequent and cheap: everything that programs on the computer leave for us.
    pub(crate) async fn quick(&mut self) -> Result<()> {
        self.take_asks().await;
        // First, since it takes the place of a plain receipt.
        self.show_progress().await;
        self.confirm().await;
        for native in live::failed(&self.live) {
            self.handed.remove(&native);
            let title = self
                .db
                .recent("claude")?
                .into_iter()
                .find(|s| s.native.as_deref() == Some(&native))
                .map(|s| s.label())
                .unwrap_or_default();
            let text = format!("⚠️ 有一則訊息沒能送進電腦上的對話，請再傳一次。\n{title}");
            let _ = self.say("claude", &text).await;
        }
        let found = self.desktop();
        self.sweep().await;
        self.pump()?;
        self.tell_waiting().await;
        if found? && self.flush().await.is_err() {
            self.ui.status(UNSENT)
        }
        Ok(())
    }
    /// Whether the conversation is open on the computer and takes messages there. The
    /// answer comes back as a notice, so those must be on.
    fn listens(&self, s: &Session) -> bool {
        s.ai == "claude"
            && s.native
                .as_ref()
                .is_some_and(|n| live::listens(&self.live, &self.sessions, n))
            && (cfg!(test) || notify::reports("claude"))
    }
    fn busy(&self, s: &Session, job: i64) -> bool {
        s.ai == "claude"
            && !self.forced.contains(&job)
            // An open conversation that listens lines messages up by itself.
            && !self.listens(s)
            && !self.sessions.as_os_str().is_empty()
            && s.native
                .as_ref()
                .is_some_and(|n| agents::claude_busy(&self.sessions, n))
    }
    /// Give each topic its icon, once, so a later change by the owner stays. Telegram
    /// only accepts icons from its own set, and which ones may change.
    pub(crate) async fn icons(&self) -> Result<()> {
        let bare = |s: &str| s.replace('\u{fe0f}', "");
        let todo: Vec<_> = [("codex", ["💻", "🤖"]), ("claude", ["⭐", "🧠"])]
            .into_iter()
            .map(|(ai, wanted)| (ai, wanted, format!("icon{ai}{}", self.b.topic(ai))))
            .filter(|(ai, _, key)| self.b.agents.enabled(ai) && self.db.meta(key).is_empty())
            .collect();
        if todo.is_empty() {
            return Ok(());
        }
        let set = self
            .api
            .call("getForumTopicIconStickers", json!({}))
            .await?;
        let set: Vec<(String, &str)> = set
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|s| Some((bare(s["emoji"].as_str()?), s["custom_emoji_id"].as_str()?)))
            .collect();
        for (ai, wanted, key) in todo {
            let found = wanted.iter().find_map(|w| set.iter().find(|s| s.0 == *w));
            let Some((emoji, id)) = found else {
                continue;
            };
            self.api
                .call("editForumTopic", json!({"chat_id":self.b.owner,"message_thread_id":self.b.topic(ai),"icon_custom_emoji_id":id}))
                .await?;
            self.db.set(&key, emoji)?
        }
        Ok(())
    }
    /// Show the buttons below the text field, once per topic. Telegram ties them to a message.
    pub(crate) async fn keys(&self, ai: &str) -> Result<()> {
        let rows: Vec<Vec<&str>> = KEYS
            .chunks(2)
            .map(|row| row.iter().map(|key| key.0).collect())
            .collect();
        self.api
            .call("sendMessage", json!({
                "chat_id":self.b.owner,"message_thread_id":self.b.topic(ai),
                "text":format!("⌨️ 常用按鈕在輸入框下方，可用旁邊的圖示收合。\n按鈕不見時，傳送 /help 就會再出現。\n\n{HELP}"),
                "disable_notification":true,
                "reply_markup":{"keyboard":rows,"resize_keyboard":true}
            }))
            .await?;
        self.db.set(&format!("keys{ai}{}", self.b.topic(ai)), "1")
    }
    pub(crate) async fn all_keys(&self) {
        for ai in ["codex", "claude"] {
            let key = format!("keys{ai}{}", self.b.topic(ai));
            if self.b.agents.enabled(ai) && self.db.meta(&key).is_empty() {
                let _ = self.keys(ai).await;
            }
        }
    }
    /// Let the plugin for open conversations follow the notices switch.
    pub fn plugin(&self) {
        let (bus, ui) = (self.bus.clone(), self.ui.clone());
        let on = notify::wanted(&self.inbox) && self.b.agents.claude;
        std::thread::spawn(move || {
            match live::sync(&service::claude_home(), &service::plugin(), on) {
                Ok(true) => drop(bus.send(Event::Plugin)),
                Ok(false) => {}
                Err(_) => ui.status("無法更新 Claude 外掛，請確認 claude 指令可用"),
            }
        });
    }
    pub(crate) fn pump(&mut self) -> Result<()> {
        self.settling.retain(|_, until| *until > Instant::now());
        for (id, sid, prompt) in self.db.queued()? {
            if self.settling.contains_key(&id) {
                continue;
            }
            if self.running.values().any(|job| job.s.id == sid) {
                continue;
            }
            let s = self.db.session(&sid)?;
            // Two programs in one conversation would overwrite each other's work.
            if self.busy(&s, id) {
                continue;
            }
            self.db
                .0
                .execute("UPDATE jobs SET state='running' WHERE id=?", [id])?;
            let cancel = CancellationToken::new();
            self.running.insert(
                id,
                Running {
                    s: s.clone(),
                    cancel: cancel.clone(),
                    steps: vec![],
                    fresh: false,
                    last: None,
                    started: SystemTime::now(),
                    model: String::new(),
                },
            );
            // Without notices the answer would stay on the computer.
            let queue = s.ai == "codex" && notify::reports("codex");
            let images = images::of(&self.images, id);
            // Also when it is not open yet, as the desktop app can open it.
            let live = (s.ai == "claude"
                && s.native.is_some()
                && !self.live.as_os_str().is_empty()
                && (cfg!(test) || notify::reports("claude")))
            .then(|| {
                let text = live::text(&prompt, &images);
                (s.native.clone().unwrap_or_default(), text)
            });
            let run = agents::run(id, s, prompt, images, self.bus.clone(), cancel, queue);
            if let Some((native, text)) = live {
                let (dir, sessions) = (self.live.clone(), self.sessions.clone());
                let bus = self.bus.clone();
                tokio::spawn(live::run(
                    dir,
                    sessions,
                    self.claude.clone(),
                    native,
                    id,
                    text,
                    bus,
                    run,
                ));
            } else {
                tokio::spawn(run);
            }
        }
        self.ui.count(self.running.len());
        Ok(())
    }
    pub(crate) async fn event(&mut self, e: Event) -> Result<()> {
        match e {
            Event::Native(id, native) => {
                if let Some(j) = self.running.get(&id) {
                    if self
                        .db
                        .0
                        .execute(
                            "UPDATE sessions SET native=? WHERE id=?",
                            rusqlite::params![native, j.s.id],
                        )
                        .is_err()
                    {
                        j.cancel.cancel()
                    }
                }
            }
            Event::Progress(id, text) => {
                let Some(j) = self.running.get_mut(&id) else {
                    return Ok(());
                };
                // An empty step only says that the task started.
                if !text.is_empty() {
                    j.steps.push(text)
                }
                j.fresh = true
            }
            Event::Ask(id, request, reply) => {
                let Some(j) = self.running.get(&id) else {
                    return Ok(());
                };
                if j.cancel.is_cancelled() {
                    return Ok(());
                }
                let place = format!("{} · #{id}", j.s.asker());
                let from = (j.s.ai.clone(), place, j.s.cwd.clone());
                let reply = Reply::Job(Some(reply));
                // The ID may have become known only since the task started.
                let talk = self.db.session(&j.s.id)?.native.unwrap_or_default();
                let mut q = Question::new(Source::Job(id), from, request, reply, LIMIT);
                q.talk = talk;
                self.put(q).await
            }
            Event::Model(id, model) => {
                if let Some(j) = self.running.get_mut(&id) {
                    j.model = model
                }
            }
            Event::Usage(id, used, size) => {
                if let Some(j) = self.running.get(&id) {
                    self.db.set(
                        &format!("context{}", j.s.id),
                        &json!([used, size]).to_string(),
                    )?
                }
            }
            Event::Limits(ai, limits) => {
                self.keep_limits(ai, &limits)?;
                // Said again after the next reading, if it did not arrive.
                let _ = self.warn(ai, &limits).await;
            }
            Event::Drawn(sid, picture, asked) => {
                let s = self.db.session(&sid)?;
                let entry = match picture {
                    Ok(file) => images::entry(&file),
                    Err(title) => format!("🖼 {title}\n無法轉成圖片，請在電腦上查看。"),
                };
                self.db.attach(&s, &entry, !asked)?
            }
            Event::Plugin => {
                let text = "✅ 已設定好 Claude Code。請在電腦上完全結束 Claude 再重新打開，之後從這裡傳的訊息會直接出現在開著的對話。";
                // Only a notice. Losing it must not end the connection.
                let _ = self.say("claude", text).await;
            }
            Event::Health(found) => {
                let text = json!(found).to_string();
                let before = self.db.meta("health");
                // Once per problem, also across restarts.
                if text != before && !found.is_empty() {
                    let ai = if found[0].starts_with("Codex") {
                        "codex"
                    } else {
                        "claude"
                    };
                    self.ui.status(&found[0]);
                    let told = self.say(ai, &format!("⚠️ {}", found.join("\n⚠️ "))).await;
                    if told.is_err() {
                        // The next check finds it again.
                        return Ok(());
                    }
                }
                if found.is_empty() && before.contains(&self.ui.get().status) {
                    self.ui.status(&self.well)
                }
                self.db.set("health", &text)?
            }
            Event::End(id, state, answer) => {
                if let Some(j) = self.running.remove(&id) {
                    if let Some(native) = self.db.session(&j.s.id)?.native {
                        // The desktop app answers a sent message, so let its notice through.
                        if state == "sent" {
                            self.ended.remove(&native);
                            if let Some(asked) = self.db.asked(id) {
                                self.handed.entry(native.clone()).or_default().push(asked)
                            }
                            self.remote.insert(native);
                        } else {
                            self.ended.insert(native, Instant::now());
                        }
                    }
                    let mut s = self.db.session(&j.s.id)?;
                    self.name(&mut s)?;
                    self.db.finish(id, &state, &answer, &j.model)?;
                    if state == "done" {
                        let s = self.db.session(&j.s.id)?;
                        self.attach(&s, &s.cwd, &answer, j.started, true)?;
                        if let Some(native) = s.native.as_ref().filter(|_| {
                            s.ai == "claude" && self.from_new(&s) && self.claude.installed()
                        }) {
                            let key = format!("import{native}");
                            if self.db.meta(&key).is_empty() {
                                self.db.set(&key, "0")?
                            }
                        }
                    }
                    self.clear(id)
                }
            }
        }
        Ok(())
    }
    /// Take back a message about trouble that has passed. Others stay.
    pub(crate) fn recovered(&self) {
        let shown = self.ui.get().status;
        let passed = match shown.as_str() {
            BROKEN | UNREAD => true,
            UNSENT => self.db.pending(0).is_ok_and(|next| next.is_none()),
            _ => TROUBLE.contains(&shown.as_str()),
        };
        if passed {
            self.ui.status(&self.well)
        }
    }
    /// The first update that is not dealt with yet.
    fn offset(&self) -> i64 {
        self.db.meta("offset").parse().unwrap_or(self.b.offset)
    }
    pub async fn listen(&mut self) -> Result<()> {
        let mut delay = 1;
        let mut ticker = tokio::time::interval(Duration::from_secs(10));
        let mut checked = None;
        let wake = crate::watch::folders(vec![self.asks.clone(), self.inbox.clone()]);
        // Looking at a normally empty folder is cheap, and not every system can tell.
        let mut quick = tokio::time::interval(Duration::from_millis(500));
        quick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            let offset = self.offset();
            let api = self.api.clone();
            let poll = api.updates(offset);
            tokio::pin!(poll);
            let incoming = loop {
                tokio::select! {
                                updates=&mut poll=>break updates,
                                Some(event)=self.events.recv()=>{
                                let finished=matches!(event,Event::End(..)|Event::Drawn(..));
                                self.event(event).await?;self.pump()?;
                                if finished && self.flush().await.is_err(){self.ui.status(UNSENT)}
                                }
                                _=ticker.tick()=>{
                                self.buttons.retain(|_,b|b.expires>Instant::now());
                if checked.is_none_or(|t: Instant| t.elapsed().as_secs() >= 600){checked=Some(Instant::now());self.check();self.watch_limits();self.db.expire(now())?}
                                if self.flush().await.is_err(){self.ui.status(UNSENT)}
                                // Only a convenience, and tried again later.
                                let _=self.import().await;
                                }
                                _=wake.notified()=>if self.quick().await.is_err(){self.ui.status(UNREAD)},
                                _=quick.tick()=>if self.quick().await.is_err(){self.ui.status(UNREAD)}
                                }
            };
            match incoming {
                Ok(updates) => {
                    delay = 1;
                    self.recovered();
                    for u in updates {
                        let Some(id) = u["update_id"].as_i64() else {
                            continue;
                        };
                        if id < self.offset() {
                            continue;
                        }
                        if !self.receive(id, &u).await {
                            // Not confirmed, so Telegram sends it again.
                            tokio::time::sleep(Duration::from_secs(2)).await;
                            break;
                        }
                        self.db.set("offset", &(id + 1).to_string())?;
                        self.pump()?;
                    }
                }
                Err(e) => {
                    let code = refusal(&e).map(|r| r.code);
                    ensure!(
                        code != Some(409),
                        Told("有其他程序正在收件，請關閉另一個 Bot 連線")
                    );
                    ensure!(code != Some(401), Told(DISABLED));
                    self.ui.status(BROKEN);
                    tokio::time::sleep(Duration::from_secs(delay)).await;
                    delay = (delay * 2).min(60)
                }
            }
        }
    }
}
