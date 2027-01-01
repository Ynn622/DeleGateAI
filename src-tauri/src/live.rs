//! Hand a message to a conversation that is open in the Claude desktop app or a terminal.
//! Our plugin in that conversation takes it from a private folder and submits it, so it
//! appears there at once and no second program works on the same conversation.
use crate::agents::{claude_spare, claude_state, Bus, Event};
use anyhow::{ensure, Result};
use serde_json::{json, Value};
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const NAME: &str = "telegram-ai-hub@telegram-ai-hub";
const FILES: [(&str, &str); 4] = [
    (
        ".claude-plugin/plugin.json",
        include_str!("../plugin/.claude-plugin/plugin.json"),
    ),
    (
        ".claude-plugin/marketplace.json",
        include_str!("../plugin/.claude-plugin/marketplace.json"),
    ),
    (
        "hooks/hooks.json",
        include_str!("../plugin/hooks/hooks.json"),
    ),
    (
        "hooks/register.ts",
        include_str!("../plugin/hooks/register.ts"),
    ),
];
/// The Claude desktop app. It runs a program only for conversations somebody looked at,
/// and ends it after 30 idle minutes, so others have to be opened there first.
#[derive(Clone)]
pub struct Desktop {
    /// Its notes about each conversation in the sidebar. Empty means off.
    pub records: PathBuf,
    /// Open a conversation. False if the app is not running.
    pub open: fn(&str) -> bool,
    /// Whether switching to another conversation there disturbs nobody.
    pub quiet: fn() -> bool,
    /// What the notes said, by file. They are large, and few change between two looks.
    pub seen: Arc<Mutex<HashMap<PathBuf, Seen>>>,
}
type Notes = HashMap<String, bool>;
/// The part of a note that matters, and the time and size of the file it is from.
#[derive(Clone)]
pub struct Seen {
    stamp: (Option<SystemTime>, u64),
    /// Conversation, and whether it is archived.
    about: Option<(String, bool)>,
    /// Imported, but never used there.
    unused: bool,
    used: i64,
}
impl Seen {
    fn read(file: PathBuf, stamp: (Option<SystemTime>, u64)) -> Self {
        let v = read(file);
        Self {
            stamp,
            about: v["cliSessionId"]
                .as_str()
                .map(str::to_owned)
                .zip(v["isArchived"].as_bool()),
            unused: v["fromCliTranscript"] == true && v["completedTurns"].is_null(),
            used: v["lastFocusedAt"].as_i64().unwrap_or(0),
        }
    }
}
/// All notes together.
#[derive(Default)]
struct Sidebar {
    /// Conversations and whether they are archived, for the account in use.
    current: Notes,
    /// The same for all accounts, where the one in use decides.
    all: Notes,
    /// Imported but never used there.
    unused: HashSet<String>,
    /// The folder of the account in use.
    place: Option<PathBuf>,
}
impl Desktop {
    pub fn off() -> Self {
        Self {
            records: PathBuf::new(),
            open: |_| false,
            quiet: || false,
            seen: Arc::default(),
        }
    }
    pub fn here() -> Self {
        Self {
            records: dirs::data_dir()
                .filter(|_| cfg!(target_os = "macos"))
                .map(|d| d.join("Claude/claude-code-sessions"))
                .unwrap_or_default(),
            open: show,
            quiet,
            seen: Arc::default(),
        }
    }
    pub fn installed(&self) -> bool {
        self.records.is_dir()
    }
    /// Whether the conversation is in the sidebar of the account in use. Opening one that
    /// is not would import it, and opening an archived one would bring it back. Imported
    /// ones that nobody used there would not take a message. The format is not documented,
    /// so anything unexpected counts as no.
    pub fn has(&self, native: &str) -> bool {
        let seen = self.look();
        uuid::Uuid::parse_str(native).is_ok()
            && seen.current.get(native) == Some(&false)
            && !seen.unused.contains(native)
    }
    /// Conversations of all accounts, and whether they are archived.
    pub fn notes(&self) -> Notes {
        self.look().all
    }
    /// Where the desktop app makes a folder for each conversation without a project, for
    /// the account in use. It shows conversations in such a folder as having none.
    pub fn scratch(&self) -> Option<PathBuf> {
        let folder = self.look().place?;
        let own = folder.strip_prefix(&self.records).ok()?;
        Some(self.records.with_file_name("scratch-workspaces").join(own))
    }
    fn look(&self) -> Sidebar {
        let mut out = Sidebar::default();
        if self.records.as_os_str().is_empty() {
            return out;
        }
        let dirs = |p: &Path| fs::read_dir(p).into_iter().flatten().flatten();
        let mut seen = self.seen.lock().unwrap_or_else(|e| e.into_inner());
        let mut before = std::mem::take(&mut *seen);
        // One folder per account and organization. The one used last is the current one.
        let mut newest = 0;
        for folder in dirs(&self.records).flat_map(|a| dirs(&a.path()).collect::<Vec<_>>()) {
            let (mut used, mut found) = (0, Notes::new());
            for f in dirs(&folder.path()) {
                let about = f.metadata().ok();
                let stamp = (
                    about.as_ref().and_then(|m| m.modified().ok()),
                    about.map_or(0, |m| m.len()),
                );
                let path = f.path();
                let note = before
                    .remove(&path)
                    .filter(|n| n.stamp == stamp && stamp.0.is_some())
                    .unwrap_or_else(|| Seen::read(path.clone(), stamp));
                used = used.max(note.used);
                if let Some((id, archived)) = &note.about {
                    // Several notes about one conversation: one that is not archived wins.
                    *found.entry(id.clone()).or_insert(true) &= archived;
                    if note.unused {
                        out.unused.insert(id.clone());
                    }
                }
                seen.insert(path, note);
            }
            for (id, archived) in &found {
                *out.all.entry(id.clone()).or_insert(true) &= archived;
            }
            if used > newest {
                (newest, out.current) = (used, found);
                out.place = Some(folder.path())
            }
        }
        out.all.extend(out.current.clone());
        out
    }
}
/// Opening a conversation switches the view, so not while somebody may be reading there.
fn quiet() -> bool {
    let ask = |args: &[&str]| {
        let out = std::process::Command::new("/usr/bin/lsappinfo")
            .args(args)
            .output()
            .ok()?;
        Some(String::from_utf8_lossy(&out.stdout).trim().to_string()).filter(|s| !s.is_empty())
    };
    crate::ask::idle() >= 10.0
        || ask(&["front"])
            .and_then(|front| ask(&["info", "-only", "name", &front]))
            .is_some_and(|name| !name.contains("\"Claude\""))
}
/// Uses the same link as `claude --resume <id> --desktop`, but stays in the background.
fn show(native: &str) -> bool {
    let run = |name: &str, args: &[&str]| {
        std::process::Command::new(name)
            .args(args)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
    };
    run("/usr/bin/pgrep", &["-x", "Claude"])
        && run(
            "/usr/bin/open",
            &[
                "-g",
                "-b",
                "com.anthropic.claudefordesktop",
                &format!("claude://resume?session={native}"),
            ],
        )
}
/// Have the desktop app open the conversation, and wait until it listens.
async fn wake(dir: &Path, sessions: &Path, native: &str, desktop: Desktop) -> bool {
    // Another program has it open, but does not listen.
    if claude_state(sessions, native).is_some() {
        return false;
    }
    // Left by an earlier program, and the new one makes its own.
    let _ = fs::remove_file(dir.join(format!("{native}.open")));
    let id = native.to_string();
    let opened = tokio::task::spawn_blocking(move || desktop.has(&id) && (desktop.open)(&id)).await;
    if !opened.unwrap_or(false) {
        return false;
    }
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(8) {
        if listens(dir, sessions, native) {
            return true;
        }
        if claude_spare(sessions, native) {
            return false;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    false
}
/// The plugin looks every 0.4 seconds.
const WAIT: Duration = Duration::from_millis(2500);

/// Prepare the folder, and drop what an earlier run of the app left there.
pub fn prepare(dir: &Path) -> Result<()> {
    fs::create_dir_all(dir)?;
    for f in fs::read_dir(dir)?.flatten() {
        if f.path().extension().is_none_or(|e| e != "open") {
            let _ = fs::remove_file(f.path());
        }
    }
    Ok(())
}
/// Whether a running conversation listens. The mark alone may be from a crashed one.
pub fn listens(dir: &Path, sessions: &Path, native: &str) -> bool {
    !dir.as_os_str().is_empty()
        && dir.join(format!("{native}.open")).exists()
        && claude_state(sessions, native).is_some()
        && !claude_spare(sessions, native)
}
/// True once the conversation has taken the message.
pub async fn hand(dir: &Path, native: &str, job: i64, text: &str) -> Result<bool> {
    let base = dir.join(format!("{native}.{job}"));
    let file = |end: &str| {
        let mut name = base.clone().into_os_string();
        name.push(end);
        PathBuf::from(name)
    };
    let at = SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis() as u64;
    fs::write(file(".part"), json!({"text":text,"at":at}).to_string())?;
    fs::rename(file(".part"), file(".json"))?;
    let start = Instant::now();
    while start.elapsed() < WAIT {
        tokio::time::sleep(Duration::from_millis(30)).await;
        if !file(".json").exists() {
            return Ok(true);
        }
    }
    // Whoever renames it first has it, so a message never runs twice.
    if fs::rename(file(".json"), file(".late")).is_err() {
        return Ok(true);
    }
    let _ = fs::remove_file(file(".late"));
    Ok(false)
}
/// Conversations that took a message but then could not submit it.
pub fn failed(dir: &Path) -> Vec<String> {
    let mut out = vec![];
    for f in fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = f.file_name().to_string_lossy().to_string();
        if name.ends_with(".failed") && fs::remove_file(f.path()).is_ok() {
            out.extend(name.split('.').next().map(str::to_owned))
        }
    }
    out
}
/// The pictures are files on this computer, and the conversation can read them.
pub fn text(prompt: &str, images: &[PathBuf]) -> String {
    if images.is_empty() {
        return prompt.into();
    }
    let list: Vec<String> = images.iter().map(|p| p.display().to_string()).collect();
    format!(
        "{prompt}\n\n我從手機傳了圖片，請先用 Read 讀取：\n{}",
        list.join("\n")
    )
    .trim_start()
    .into()
}
/// Deliver one message. `other` is the usual way, for when nobody takes it.
pub async fn run(
    dir: PathBuf,
    sessions: PathBuf,
    desktop: Desktop,
    native: String,
    job: i64,
    text: String,
    bus: Bus,
    other: impl std::future::Future<Output = ()>,
) {
    if !listens(&dir, &sessions, &native) && !wake(&dir, &sessions, &native, desktop).await {
        return other.await;
    }
    let busy = claude_state(&sessions, &native).is_some_and(|s| s != "idle");
    let (state, answer) = match hand(&dir, &native, job, &text).await {
        Ok(true) if busy => (
            "sent",
            "已送進電腦上的對話。它還在忙，做完目前的工作就會接著處理。",
        ),
        Ok(true) => ("sent", "已送進電腦上的對話，完成後通知你。"),
        // Two programs in one conversation would overwrite each other's work.
        _ if claude_state(&sessions, &native).is_some_and(|s| s != "idle") => (
            "failed",
            "電腦上的對話正在忙，而且沒有回應。訊息沒有送出，請稍後再傳一次。",
        ),
        _ => return other.await,
    };
    let _ = bus.send(Event::End(job, state.into(), answer.into()));
}

fn claude(args: &[&str]) -> Result<()> {
    let done = std::process::Command::new("claude")
        .args(args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()?;
    ensure!(done.success(), "claude plugin");
    Ok(())
}
fn read(file: PathBuf) -> Value {
    fs::read(file)
        .ok()
        .and_then(|d| serde_json::from_slice(&d).ok())
        .unwrap_or_default()
}
/// What has to be done so that the plugin follows the notices switch.
#[derive(Debug, PartialEq)]
pub enum Step {
    Nothing,
    Install,
    Update,
    Remove,
}
/// `home` is Claude's settings folder.
pub fn step(home: &Path, on: bool) -> Step {
    let ours: Value = serde_json::from_str(FILES[0].1).unwrap_or_default();
    let set = &read(home.join("settings.json"))["enabledPlugins"][NAME];
    let have = read(home.join("plugins/installed_plugins.json"));
    match (on, set.as_bool()) {
        (true, None) => Step::Install,
        (true, Some(true)) if have["plugins"][NAME][0]["version"] != ours["version"] => {
            Step::Update
        }
        (false, Some(_)) => Step::Remove,
        // Switched off in Claude itself, which is the user's own choice.
        _ => Step::Nothing,
    }
}
/// Carry that out with Claude's own commands, which takes some seconds. True means that
/// open conversations have to be started again to get the plugin.
pub fn sync(home: &Path, plugin: &Path, on: bool) -> Result<bool> {
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let step = step(home, on && cfg!(target_os = "macos"));
    match step {
        Step::Nothing => return Ok(false),
        Step::Remove => {
            claude(&["plugin", "uninstall", NAME])?;
            claude(&["plugin", "marketplace", "remove", "telegram-ai-hub"])?;
            return Ok(false);
        }
        _ => {}
    }
    for (name, text) in FILES {
        let file = plugin.join(name);
        fs::create_dir_all(file.parent().unwrap())?;
        fs::write(file, text)?;
    }
    if step == Step::Install {
        claude(&["plugin", "marketplace", "add", &plugin.to_string_lossy()])?;
        claude(&["plugin", "install", NAME])?;
    } else {
        claude(&["plugin", "marketplace", "update", "telegram-ai-hub"])?;
        claude(&["plugin", "update", NAME])?;
    }
    Ok(true)
}
