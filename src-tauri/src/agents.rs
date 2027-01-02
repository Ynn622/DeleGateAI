use crate::{
    ask::{Act, Answer, Request, LIMIT},
    drawing::Drawing,
    images,
    store::Session,
    telegram::redact,
};
use anyhow::{anyhow, bail, ensure, Result};
use serde_json::{json, Value};
use std::{
    collections::{HashMap, VecDeque},
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    process::Stdio,
    time::{Duration, UNIX_EPOCH},
};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader, Lines},
    process::{Child, ChildStdout, Command},
    sync::{mpsc::UnboundedSender, oneshot},
    time::timeout,
};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

const TAIL: u64 = 1024 * 1024;

const SENT: &str = "已送到電腦，完成後通知你。太久沒回應時，可能是電腦在等你按同意。";
/// Other tools answer permission requests through HTTP hooks, and some refuse every
/// session without a window. The owner decides on the phone, so leave those out here.
const PHONE_ONLY: &str = r#"{"allowedHttpHookUrls":[]}"#;
const FORKED: &str = "\n\nℹ️ 電腦正開著原本的對話，所以這次另開分支接續。原對話不會出現這則內容，之後回覆這裡會接續分支。";

pub enum Event {
    Native(i64, String),
    Progress(i64, String),
    Ask(i64, Request, oneshot::Sender<Answer>),
    /// The model at work. It may change during a task.
    Model(i64, String),
    /// Tokens in the conversation, and how many fit.
    Usage(i64, u64, u64),
    Limits(&'static str, Vec<Limit>),
    Health(Vec<String>),
    /// A drawing of this conversation became a picture, or only its title is left. Last,
    /// whether the phone asked for it.
    Drawn(String, Result<PathBuf, String>, bool),
    /// The plugin for open Claude conversations was installed or updated.
    Plugin,
    End(i64, String, String),
}
/// Part of an allowance: its name, percent left, and when it resets (Unix time).
pub type Limit = (String, i64, i64);
pub type Bus = UnboundedSender<Event>;
struct Process {
    child: Child,
    lines: Lines<BufReader<ChildStdout>>,
}
impl Process {
    fn launch(name: &str, args: &[&str], cwd: &Path) -> Result<Self> {
        #[cfg(test)]
        let name = cwd.join(name);
        let mut cmd = Command::new(name);
        cmd.args(args)
            .current_dir(cwd)
            .env(crate::notify::CHILD, "1")
            .kill_on_drop(true)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        #[cfg(unix)]
        cmd.process_group(0);
        #[cfg(windows)]
        cmd.creation_flags(0x08000000);
        let mut child = cmd.spawn()?;
        let lines = BufReader::new(child.stdout.take().unwrap()).lines();
        Ok(Self { child, lines })
    }
    async fn send(&mut self, v: Value) -> Result<()> {
        self.child
            .stdin
            .as_mut()
            .unwrap()
            .write_all(format!("{v}\n").as_bytes())
            .await?;
        Ok(())
    }
    async fn read(&mut self) -> Result<Value> {
        let line = self
            .lines
            .next_line()
            .await?
            .ok_or_else(|| anyhow!("CLI closed"))?;
        Ok(serde_json::from_str(&line)?)
    }
    async fn rpc(&mut self, id: i64, method: &str, params: Value) -> Result<Value> {
        self.send(json!({"id":id,"method":method,"params":params}))
            .await?;
        loop {
            let m = self.read().await?;
            if m["method"].is_string() {
                if !m["id"].is_null() {
                    self.unsupported(&m).await?
                }
            } else if m["id"] == id {
                ensure!(
                    m["error"].is_null(),
                    "{method}: {}",
                    m["error"]["message"].as_str().unwrap_or("RPC failure")
                );
                return Ok(m["result"].clone());
            }
        }
    }
    async fn unsupported(&mut self, m: &Value) -> Result<()> {
        self.send(
            json!({"id":m["id"],"error":{"code":-32601,"message":"Requires local confirmation"}}),
        )
        .await
    }
    async fn init(&mut self) -> Result<()> {
        self.rpc(
            1,
            "initialize",
            json!({"clientInfo":{"name":"telegram_ai_hub","version":env!("CARGO_PKG_VERSION")}}),
        )
        .await?;
        self.send(json!({"method":"initialized"})).await
    }
}
impl Drop for Process {
    fn drop(&mut self) {
        #[cfg(unix)]
        if let Some(pid) = self.child.id() {
            // The child was launched as the leader of a new process group.
            unsafe {
                libc::kill(-(pid as i32), libc::SIGTERM);
            }
        }
        let _ = self.child.start_kill();
    }
}

/// `notes` tells which Claude conversations the desktop app knows and has archived.
pub async fn history(ai: &str, notes: HashMap<String, bool>) -> Vec<Session> {
    if ai == "claude" {
        return tokio::task::spawn_blocking(move || claude_history(&notes))
            .await
            .unwrap_or_default();
    }
    timeout(Duration::from_secs(12), codex_history())
        .await
        .ok()
        .and_then(Result::ok)
        .unwrap_or_default()
}
async fn codex_history() -> Result<Vec<Session>> {
    let mut p = Process::launch("codex", &["app-server"], &dirs::home_dir().unwrap())?;
    p.init().await?;
    let data = p
        .rpc(
            2,
            "thread/list",
            json!({"limit":20,"sortKey":"updated_at","archived":false}),
        )
        .await?;
    Ok(data["data"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|t| {
            if t["status"]["type"] == "active" {
                return None;
            }
            let id = t["id"].as_str()?;
            let title = t["name"]
                .as_str()
                .map(str::to_owned)
                .or_else(|| t["preview"].as_str().map(short))
                .filter(|t| !t.trim().is_empty())
                .unwrap_or_else(|| format!("Codex {}", suffix(id)));
            Some(Session::new(
                "codex",
                t["cwd"].as_str()?.into(),
                Some(id.into()),
                title,
                t["updatedAt"].as_i64().unwrap_or(0) * 1000,
            ))
        })
        .collect())
}
fn suffix(id: &str) -> String {
    id.chars()
        .skip(id.chars().count().saturating_sub(6))
        .collect()
}
/// Whether a conversation from our own list can still be continued. Both assistants keep
/// each one in a file named after it, and Codex moves archived ones elsewhere.
pub fn kept(ai: &str, home: &Path, native: &str) -> bool {
    fn find(dir: &Path, depth: u8, ends: &dyn Fn(&str) -> bool) -> bool {
        std::fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .any(|f| {
                let folder = f.file_type().is_ok_and(|t| t.is_dir());
                if folder {
                    depth > 0 && find(&f.path(), depth - 1, ends)
                } else {
                    ends(&f.file_name().to_string_lossy())
                }
            })
    }
    let (dir, depth) = if ai == "claude" {
        (home.join("projects"), 1)
    } else {
        // Sorted by year, month and day.
        (home.join("sessions"), 3)
    };
    // Without the folder nothing is known.
    !dir.is_dir() || find(&dir, depth, &|name| name.contains(native))
}
fn claude_history(notes: &HashMap<String, bool>) -> Vec<Session> {
    let root = std::env::var_os("CLAUDE_CONFIG_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| dirs::home_dir().unwrap().join(".claude"))
        .join("projects");
    claude_index(&root, notes)
}
pub(crate) fn claude_index(root: &Path, notes: &HashMap<String, bool>) -> Vec<Session> {
    let mut files = vec![];
    for d in std::fs::read_dir(root).into_iter().flatten().flatten() {
        if !d.file_type().is_ok_and(|t| t.is_dir()) {
            continue;
        }
        for f in std::fs::read_dir(d.path()).into_iter().flatten().flatten() {
            if !f.file_type().is_ok_and(|t| t.is_file()) {
                continue;
            }
            let path = f.path();
            if path.extension().and_then(|s| s.to_str()) != Some("jsonl") {
                continue;
            }
            let id = path.file_stem().unwrap().to_string_lossy().to_string();
            if Uuid::parse_str(&id).is_err() || notes.get(&id) == Some(&true) {
                continue;
            }
            let time = f
                .metadata()
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .unwrap_or_default()
                .as_millis() as i64;
            files.push((time, path, id))
        }
    }
    files.sort_by_key(|v| std::cmp::Reverse(v.0));
    files
        .into_iter()
        .take(200)
        .filter_map(|(time, path, id)| {
            let (dir, desktop) = transcript_start(&path, &id)?;
            // Started in the desktop app, which no longer lists it.
            if desktop && !notes.is_empty() && !notes.contains_key(&id) {
                return None;
            }
            let title = title_in(&path, &id)
                .or_else(|| first_words(&path, &id))
                .unwrap_or_else(|| format!("Claude Code {}", suffix(&id)));
            Some(Session::new("claude", dir, Some(id), title, time))
        })
        .take(30)
        .collect()
}
fn transcript(root: &Path, id: &str) -> Option<PathBuf> {
    std::fs::read_dir(root)
        .ok()?
        .flatten()
        .map(|d| d.path().join(format!("{id}.jsonl")))
        .find(|p| p.is_file())
}
/// The folder a conversation was started in. Claude reports the one it is at right now,
/// which changes with every `cd`.
pub fn claude_folder(root: &Path, id: &str) -> Option<PathBuf> {
    let (dir, _) = transcript_start(&transcript(root, id)?, id)?;
    dir.is_dir().then_some(dir)
}
/// The name the Claude app shows. It is repeated near the end of the transcript.
pub fn claude_title(root: &Path, id: &str) -> Option<String> {
    let path = transcript(root, id)?;
    title_in(&path, id)
}
fn title_in(path: &Path, id: &str) -> Option<String> {
    let mut file = std::fs::File::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    file.seek(SeekFrom::Start(len.saturating_sub(TAIL))).ok()?;
    let mut data = vec![];
    file.take(TAIL).read_to_end(&mut data).ok()?;
    let last = |kind: &str, field: &str| {
        data.split(|b| *b == b'\n')
            .rev()
            // Most lines are long and about something else.
            .filter(|l| l.windows(field.len()).any(|w| w == field.as_bytes()))
            .filter_map(|l| serde_json::from_slice::<Value>(l).ok())
            .filter(|v| v["type"] == kind && v["sessionId"] == id)
            .find_map(|v| Some(v[field].as_str()?.trim().to_string()))
            .filter(|t| !t.is_empty())
    };
    last("custom-title", "customTitle").or_else(|| last("ai-title", "aiTitle"))
}
/// The start of the first message, for a conversation that got no name.
fn first_words(path: &Path, id: &str) -> Option<String> {
    let mut data = vec![];
    let file = std::fs::File::open(path).ok()?;
    file.take(256 * 1024).read_to_end(&mut data).ok()?;
    data.split(|b| *b == b'\n')
        .filter_map(|l| serde_json::from_slice::<Value>(l).ok())
        .filter(|v| v["type"] == "user" && v["sessionId"] == id && v["isMeta"] != true)
        .filter_map(|v| user_text(&v))
        // Commands and notes of the program itself are kept in tags.
        .find(|t| !t.is_empty() && !t.starts_with('<'))
        .map(|t| short(&t))
}
fn short(text: &str) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    line.chars().take(40).collect()
}
fn user_text(v: &Value) -> Option<String> {
    let content = &v["message"]["content"];
    // Results of tools are kept as messages of the user too.
    let text = content.as_str().or_else(|| {
        content
            .as_array()?
            .iter()
            .find_map(|part| part["text"].as_str())
    })?;
    Some(text.trim().to_string())
}
/// The message that started the latest turn of a conversation.
pub fn claude_asked(root: &Path, id: &str) -> Option<String> {
    let path = transcript(root, id)?;
    let data = std::fs::read(path).ok()?;
    data.split(|b| *b == b'\n')
        .rev()
        .filter(|l| l.windows(13).any(|w| w == b"\"type\":\"user\""))
        .filter_map(|l| serde_json::from_slice::<Value>(l).ok())
        .filter(|v| v["type"] == "user" && v["isMeta"] != true && v["isSidechain"] != true)
        .find_map(|v| user_text(&v))
}
/// What the Claude app drew during the latest turn of a conversation, oldest first.
pub fn claude_drawings(root: &Path, id: &str) -> Vec<Drawing> {
    let Some(data) = transcript(root, id).and_then(|p| std::fs::read(p).ok()) else {
        return vec![];
    };
    let has = |line: &[u8], text: &[u8]| line.windows(text.len()).any(|w| w == text);
    let mut out = vec![];
    for line in data.split(|b| *b == b'\n').rev() {
        let (user, drew) = (
            has(line, b"\"type\":\"user\""),
            has(line, b"__show_widget\""),
        );
        if !user && !drew {
            continue;
        }
        let Ok(v) = serde_json::from_slice::<Value>(line) else {
            continue;
        };
        if v["isSidechain"] == true || v["isMeta"] == true {
            continue;
        }
        if v["type"] == "user" && user_text(&v).is_some() {
            break;
        }
        let parts = v["message"]["content"].as_array().into_iter().flatten();
        for part in parts.rev() {
            let name = part["name"].as_str().unwrap_or_default();
            if v["type"] != "assistant" || !name.ends_with("__show_widget") {
                continue;
            }
            let (id, input) = (part["id"].as_str(), &part["input"]);
            if let (Some(id), Some(code)) = (id, input["widget_code"].as_str()) {
                // Both become part of a file name.
                let plain = |t: &str, other: char| -> String {
                    let keep = |c: char| if c.is_alphanumeric() { c } else { other };
                    t.chars().take(60).map(keep).collect()
                };
                out.push(Drawing {
                    id: plain(id, '_'),
                    title: plain(input["title"].as_str().unwrap_or("圖"), ' '),
                    code: code.into(),
                })
            }
        }
    }
    out.truncate(images::PER_ANSWER);
    out.reverse();
    out
}
/// A forked transcript starts with megabytes copied from its parent under the
/// parent's session ID, so its own entries may only be found near the end.
/// Returns the folder and whether the desktop app started the conversation.
fn transcript_start(path: &Path, id: &str) -> Option<(PathBuf, bool)> {
    let mut file = std::fs::File::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    for (start, size) in [(0, 65536), (len.saturating_sub(TAIL), TAIL)] {
        file.seek(SeekFrom::Start(start)).ok()?;
        let mut data = vec![];
        (&mut file).take(size).read_to_end(&mut data).ok()?;
        for line in data.split(|b| *b == b'\n') {
            let Ok(v) = serde_json::from_slice::<Value>(line) else {
                continue;
            };
            if v["sessionId"] != id || v["isSidechain"] == true {
                continue;
            }
            if let Some(dir) = v["cwd"].as_str().filter(|s| Path::new(s).is_absolute()) {
                return Some((dir.into(), v["entrypoint"] == "claude-desktop"));
            }
        }
    }
    None
}
/// List every file with its full path. Only the diff may be shortened, and says so.
/// The files of a change, and whether any of them goes away.
fn written(changes: &Value) -> Act {
    let mut files = vec![];
    let mut removed = false;
    for c in changes.as_array().into_iter().flatten() {
        removed |= c["kind"]["type"] == "delete";
        for path in [&c["path"], &c["kind"]["move_path"]] {
            files.extend(path.as_str().map(String::from))
        }
    }
    if files.is_empty() {
        return Act::Other;
    }
    Act::Files(files, removed)
}
fn describe(changes: &Value) -> String {
    let changes = changes.as_array().map(Vec::as_slice).unwrap_or_default();
    let mut out = String::new();
    let mut diff = String::new();
    for c in changes {
        let kind = match c["kind"]["type"].as_str().unwrap_or("") {
            "add" => "新增",
            "delete" => "刪除",
            "update" => "修改",
            _ => return String::new(),
        };
        let Some(path) = c["path"].as_str().filter(|p| !p.is_empty()) else {
            return String::new();
        };
        out += &format!("{kind} {path}\n");
        if let Some(to) = c["kind"]["move_path"].as_str() {
            out += &format!("　移到 {to}\n")
        }
        diff += &format!("{}\n", c["diff"].as_str().unwrap_or(""))
    }
    let shown: String = diff.chars().take(1200).collect();
    let cut = shown.len() < diff.len();
    out += shown.trim_end();
    if cut {
        out += "\n…差異過長，僅顯示開頭。完整內容請在電腦查看。"
    }
    out
}
fn finish(answer: String, denied: usize) -> String {
    if denied == 0 {
        return answer;
    }
    format!("{answer}\n\n⚠️ 有 {denied} 項要求無法在手機確認，已自動拒絕。請在電腦上處理。")
}

fn span(minutes: i64) -> String {
    match minutes {
        m if m % 1440 == 0 && m > 0 => format!("{} 天額度", m / 1440),
        m if m % 60 == 0 && m > 0 => format!("{} 小時額度", m / 60),
        _ => "額度".into(),
    }
}
fn claude_limits(info: &Value) -> Vec<Limit> {
    [("five_hour", 300), ("seven_day", 10080)]
        .into_iter()
        .filter_map(|(key, minutes)| {
            let w = &info["unifiedWindows"][key];
            let left = 100.0 - w["utilization"].as_f64()? * 100.0;
            Some((
                span(minutes),
                left.round().clamp(0.0, 100.0) as i64,
                w["resetsAt"].as_i64().unwrap_or(0),
            ))
        })
        .collect()
}
async fn codex_call(method: &str, params: Value) -> Result<Value> {
    timeout(Duration::from_secs(8), async {
        let mut p = Process::launch("codex", &["app-server"], &dirs::home_dir().unwrap())?;
        p.init().await?;
        p.rpc(2, method, params).await
    })
    .await?
}
pub async fn limits(ai: &str) -> Result<Vec<Limit>> {
    let found = if ai == "codex" {
        codex_limits().await?
    } else {
        claude_usage().await?
    };
    ensure!(!found.is_empty(), "no limits");
    Ok(found)
}
/// Ask Claude Code how much is left. This sends no message and uses none of it.
async fn claude_usage() -> Result<Vec<Limit>> {
    timeout(Duration::from_secs(8), async {
        let mut p = Process::launch(
            "claude",
            &[
                "-p",
                "--verbose",
                "--input-format",
                "stream-json",
                "--output-format",
                "stream-json",
                "--no-session-persistence",
                "--strict-mcp-config",
                "--settings",
                r#"{"disableAllHooks":true}"#,
            ],
            &dirs::home_dir().unwrap(),
        )?;
        let request = json!({"subtype":"get_usage","skip_behaviors":true});
        p.send(json!({"type":"control_request","request_id":"usage","request":request}))
            .await?;
        loop {
            let m = p.read().await?;
            if m["type"] == "control_response" {
                return Ok(claude_windows(&m["response"]["response"]["rate_limits"]));
            }
        }
    })
    .await?
}
pub(crate) fn claude_windows(limits: &Value) -> Vec<Limit> {
    [("five_hour", 300), ("seven_day", 10080)]
        .into_iter()
        .filter_map(|(key, minutes)| {
            let w = &limits[key];
            let left = 100.0 - w["utilization"].as_f64()?;
            let reset = w["resets_at"].as_str().and_then(crate::store::moment);
            Some((
                span(minutes),
                left.round().clamp(0.0, 100.0) as i64,
                reset.unwrap_or(0),
            ))
        })
        .collect()
}
async fn codex_limits() -> Result<Vec<Limit>> {
    let r = codex_call("account/rateLimits/read", Value::Null).await?;
    Ok(["primary", "secondary"]
        .into_iter()
        .filter_map(|key| {
            let w = &r["rateLimits"][key];
            Some((
                span(w["windowDurationMins"].as_i64().unwrap_or(0)),
                (100 - w["usedPercent"].as_i64()?).clamp(0, 100),
                w["resetsAt"].as_i64().unwrap_or(0),
            ))
        })
        .collect())
}
/// Whether every hook of ours is one that Codex will really run.
pub async fn codex_trusts_hooks() -> Result<bool> {
    let home = dirs::home_dir().unwrap();
    let r = codex_call("hooks/list", json!({"cwds":[home]})).await?;
    let ours: Vec<&Value> = r["data"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|d| d["hooks"].as_array())
        .flatten()
        .filter(|h| crate::notify::ours(h))
        .collect();
    Ok(!ours.is_empty()
        && ours.iter().all(|h| {
            h["enabled"] != false
                && matches!(h["trustStatus"].as_str(), Some("trusted" | "managed"))
        }))
}
/// Claude Code notes the state of each open conversation in its settings folder. The
/// format is not documented, so anything unexpected counts as not busy.
pub fn claude_busy(dir: &Path, native: &str) -> bool {
    claude_state(dir, native).is_some_and(|s| s != "idle")
}
/// Notes of the running programs that have a conversation open.
fn claude_open<'a>(dir: &Path, native: &'a str) -> impl Iterator<Item = Value> + 'a {
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|f| f.path().extension().is_some_and(|e| e == "json"))
        .filter_map(|f| serde_json::from_slice::<Value>(&std::fs::read(f.path()).ok()?).ok())
        .filter(move |v| v["sessionId"] == native && v["pid"].as_i64().is_some_and(alive))
}
/// The desktop app has a program ready for an imported conversation, but nobody used it
/// there yet. Such a program keeps messages of plugins waiting until somebody does.
pub fn claude_spare(dir: &Path, native: &str) -> bool {
    claude_open(dir, native).any(|v| v["spare"] == true)
}
/// State of a conversation that a running program has open.
pub fn claude_state(dir: &Path, native: &str) -> Option<String> {
    claude_open(dir, native)
        .filter_map(|v| {
            let age = crate::telegram::now() * 1000 - v["updatedAt"].as_i64().unwrap_or(0);
            let state = v["status"].as_str()?;
            // A crashed program leaves its last state behind.
            Some(if age < 6 * 3600 * 1000 { state } else { "idle" }.to_string())
        })
        .max_by_key(|s| s != "idle")
}
#[cfg(unix)]
fn alive(pid: i64) -> bool {
    pid > 0 && pid <= i32::MAX as i64 && unsafe { libc::kill(pid as i32, 0) == 0 }
}
#[cfg(not(unix))]
fn alive(_: i64) -> bool {
    false
}
fn cancels(next: &Value, request: &Value) -> bool {
    next["type"] == "control_cancel_request" && next["request_id"] == request["request_id"]
}
/// Hand a message to the program that has the thread open. False means Codex refused
/// it, so nothing was queued. An unclear outcome is an error: running the message
/// another way could then execute it twice.
async fn enqueue(cwd: &Path, id: &str, prompt: &str) -> Result<bool> {
    let name = Path::new("codex");
    #[cfg(test)]
    let name = &cwd.join(name);
    let mut cmd = Command::new(name);
    cmd.arg("queue")
        .arg(format!("--thread={id}"))
        .arg(format!("--message={prompt}"))
        .current_dir(cwd)
        .kill_on_drop(true)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    cmd.creation_flags(0x08000000);
    match timeout(Duration::from_secs(15), cmd.status()).await {
        Ok(status) => Ok(status?.success()),
        Err(_) => bail!("無法確認訊息是否已送到電腦上的對話，請先在電腦查看，避免重複執行"),
    }
}

struct Turn {
    job: i64,
    bus: Bus,
}
/// One short line about a step, without anything that looks like a secret.
fn step(verb: &str, detail: &str) -> String {
    // First take out secrets, since half of one would not be recognized.
    let line = redact(detail);
    let line = line.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut shown: String = line.chars().take(60).collect();
    if shown.len() < line.len() {
        shown.push('…')
    }
    if shown.is_empty() {
        verb.into()
    } else {
        format!("{verb}：{shown}")
    }
}
fn file_name(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}
/// What Claude is about to do with a tool.
pub(crate) fn claude_step(tool: &str, input: &Value) -> String {
    let get = |key: &str| input[key].as_str().unwrap_or_default();
    let file = file_name(get("file_path"));
    match tool {
        "Bash" => {
            let what = get("description");
            step(
                "執行",
                if what.is_empty() {
                    get("command")
                } else {
                    what
                },
            )
        }
        "Read" => step("讀取", file),
        "Edit" | "MultiEdit" => step("修改", file),
        "NotebookEdit" => step("修改", file_name(get("notebook_path"))),
        "Write" => step("寫入", file),
        "Glob" | "Grep" => step("搜尋", get("pattern")),
        "WebSearch" => step("上網搜尋", get("query")),
        // The rest of an address may hold private data.
        "WebFetch" => step("讀取網頁", get("url").split('/').nth(2).unwrap_or_default()),
        "Agent" | "Task" => step("交給子代理", get("description")),
        "Skill" => step("使用技能", get("skill")),
        _ => step("使用工具", tool.rsplit("__").next().unwrap_or(tool)),
    }
}
/// The same for an item Codex started. None for items that are not a step.
pub(crate) fn codex_step(item: &Value) -> Option<String> {
    let get = |key: &str| item[key].as_str().unwrap_or_default();
    Some(match get("type") {
        "commandExecution" => {
            // Codex wraps each command in a shell.
            let whole = get("command");
            let inner = whole.split_once(" -lc ").map_or(whole, |c| c.1);
            step("執行", inner.trim_matches(['\'', '"']))
        }
        "fileChange" => {
            let files: Vec<&str> = item["changes"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|c| c["path"].as_str())
                .map(file_name)
                .collect();
            step("修改", &files.join("、"))
        }
        "webSearch" => step("上網搜尋", get("query")),
        "mcpToolCall" => step("使用工具", get("tool")),
        _ => return None,
    })
}
impl Turn {
    async fn ask(&self, request: Request) -> Answer {
        let (tx, rx) = oneshot::channel();
        let _ = self.bus.send(Event::Ask(self.job, request, tx));
        // The hub keeps the time. This only covers a hub that went away.
        match timeout(LIMIT + Duration::from_secs(30), rx).await {
            Ok(Ok(answer)) => answer,
            _ => Answer::Deny,
        }
    }
    fn progress(&self, msg: &str) {
        let _ = self.bus.send(Event::Progress(self.job, msg.into()));
    }
    fn model(&self, id: &Value) {
        if let Some(id) = id.as_str() {
            let _ = self.bus.send(Event::Model(self.job, id.into()));
        }
    }
    fn usage(&self, used: &Value, window: &Value) {
        if let (Some(used), Some(window)) = (used.as_u64(), window.as_u64()) {
            let _ = self.bus.send(Event::Usage(self.job, used, window));
        }
    }
    fn save(&self, id: &str) -> Result<()> {
        self.bus
            .send(Event::Native(self.job, id.to_owned()))
            .map_err(|_| anyhow!("session closed"))
    }
    async fn codex(
        &self,
        s: &Session,
        prompt: &str,
        images: &[PathBuf],
        cancel: CancellationToken,
        queue: bool,
    ) -> Result<(&'static str, String)> {
        let mut p = Process::launch("codex", &["app-server"], &s.cwd)?;
        p.init().await?;
        let mut forked = false;
        let data = if let Some(ref id) = s.native {
            match p
                .rpc(2, "thread/resume", json!({"threadId":id,"cwd":s.cwd}))
                .await
            {
                // Codex allows one writer per thread, and the desktop app keeps the
                // threads it has open. Let it run the message, and only continue from
                // a copy of the conversation when that is not possible.
                Err(e) if e.to_string().contains("active writer") => {
                    if queue && enqueue(&s.cwd, id, &images::listed(prompt, images)).await? {
                        return Ok(("sent", SENT.into()));
                    }
                    forked = true;
                    p.rpc(
                        5,
                        "thread/fork",
                        json!({"threadId":id,"cwd":s.cwd,"excludeTurns":true}),
                    )
                    .await?
                }
                done => done?,
            }
        } else {
            p.rpc(2, "thread/start", json!({"cwd":s.cwd})).await?
        };
        let id = data["thread"]["id"]
            .as_str()
            .ok_or_else(|| anyhow!("thread"))?;
        ensure!(
            s.native.as_deref().is_none_or(|n| (n == id) != forked)
                && data["thread"]["status"]["type"] != "active",
            "thread busy"
        );
        self.save(id)?;
        self.model(&data["model"]);
        let mut turn = None;
        p.send(json!({"id":3,"method":"turn/start","params":{"threadId":id,"input":images::codex(prompt, images)}})).await?;
        let mut answer = String::new();
        let mut edits = HashMap::<String, (String, Act)>::new();
        let mut denied = 0;
        loop {
            let m = tokio::select! {
            _=cancel.cancelled()=>{
            if let Some(t)=turn{let _=p.send(json!({"id":4,"method":"turn/interrupt","params":{"threadId":id,"turnId":t}})).await;tokio::time::sleep(Duration::from_millis(300)).await;}
            bail!("cancelled")
            }, m=p.read()=>m?};
            let Some(method) = m["method"].as_str() else {
                if m["id"] == 3 {
                    ensure!(m["error"].is_null(), "turn failed");
                    turn = m["result"]["turn"]["id"].as_str().map(str::to_owned);
                }
                continue;
            };
            let v = &m["params"];
            if !m["id"].is_null() {
                let response = match method {
                    "item/permissions/requestApproval" => {
                        denied += 1;
                        json!({"permissions":{},"scope":"turn"})
                    }
                    "item/fileChange/requestApproval" | "item/commandExecution/requestApproval" => {
                        let (mut action, mut act) = if method == "item/fileChange/requestApproval" {
                            v["itemId"]
                                .as_str()
                                .and_then(|i| edits.get(i))
                                .cloned()
                                .unwrap_or_default()
                        } else {
                            let command = v["command"].as_str().unwrap_or_default().to_owned();
                            (command.clone(), Act::Command(command))
                        };
                        // More than this one action.
                        if !v["networkApprovalContext"].is_null()
                            || !v["additionalPermissions"].is_null()
                        {
                            act = Act::Other
                        }
                        if let Some(root) = v["grantRoot"].as_str() {
                            act = Act::Other;
                            action = format!("本對話後續可寫入 {root}\n{action}")
                        }
                        let known = v["threadId"] == id
                            && turn.as_ref().is_some_and(|t| v["turnId"] == *t)
                            && !action.is_empty();
                        if !known {
                            denied += 1
                        }
                        let mut summary = if method == "item/fileChange/requestApproval" {
                            "修改檔案".to_string()
                        } else {
                            "執行指令".to_string()
                        };
                        if let Some(why) = v["reason"].as_str().filter(|w| !w.is_empty()) {
                            summary += &format!("，AI 的說明：{why}")
                        }
                        let mut request = Request::action(&summary, &action);
                        request.act = act;
                        let ok = known && self.ask(request).await == Answer::Allow;
                        json!({"decision":if ok{"accept"}else{"decline"}})
                    }
                    "item/tool/requestUserInput" if v["threadId"] == id => {
                        let Some(request) = Request::codex(&v["questions"]) else {
                            denied += 1;
                            p.unsupported(&m).await?;
                            continue;
                        };
                        let answer = self.ask(request.clone()).await;
                        request.codex_answers(&answer)
                    }
                    _ => {
                        denied += 1;
                        p.unsupported(&m).await?;
                        continue;
                    }
                };
                p.send(json!({"id":m["id"],"result":response})).await?;
                continue;
            }
            if v["threadId"] != id {
                continue;
            }
            if method == "item/started" {
                if let Some(step) = codex_step(&v["item"]) {
                    self.progress(&step)
                }
            }
            match method {
                "model/rerouted" => self.model(&v["toModel"]),
                "thread/tokenUsage/updated" => {
                    let u = &v["tokenUsage"];
                    self.usage(&u["last"]["totalTokens"], &u["modelContextWindow"])
                }
                "item/started" if v["item"]["type"] == "fileChange" => {
                    if let Some(item) = v["item"]["id"].as_str() {
                        let changes = &v["item"]["changes"];
                        edits.insert(item.into(), (describe(changes), written(changes)));
                    }
                }
                "item/completed"
                    if v["item"]["type"] == "agentMessage"
                        && v["item"]["phase"] != "commentary" =>
                {
                    answer = v["item"]["text"].as_str().unwrap_or("").to_owned()
                }
                "turn/completed" if turn.as_ref().is_some_and(|t| v["turn"]["id"] == *t) => {
                    ensure!(
                        v["turn"]["status"] == "completed" && !answer.trim().is_empty(),
                        "empty"
                    );
                    if forked {
                        answer += FORKED
                    }
                    return Ok(("done", finish(answer, denied)));
                }
                _ => {}
            }
        }
    }
    async fn claude(&self, s: &Session, prompt: &str, images: &[PathBuf]) -> Result<String> {
        let id = s
            .native
            .clone()
            .unwrap_or_else(|| Uuid::new_v4().to_string());
        let mut p = Process::launch(
            "claude",
            &[
                "-p",
                "--verbose",
                "--input-format",
                "stream-json",
                "--output-format",
                "stream-json",
                "--permission-prompt-tool",
                "stdio",
                "--settings",
                PHONE_ONLY,
                if s.native.is_some() {
                    "--resume"
                } else {
                    "--session-id"
                },
                &id,
            ],
            &s.cwd,
        )?;
        p.send(json!({"type":"user","message":{"role":"user","content":images::claude(prompt, images)?},"parent_tool_use_id":null,"session_id":id})).await?;
        let mut context = 0u64;
        let mut held = VecDeque::new();
        loop {
            let m = match held.pop_front() {
                Some(m) => m,
                None => p.read().await?,
            };
            match m["type"].as_str().unwrap_or("") {
                "system" if m["subtype"] == "init" => {
                    ensure!(m["session_id"] == id, "wrong session");
                    self.save(&id)?
                }
                "control_request" => {
                    let r = &m["request"];
                    let tool = r["tool_name"].as_str().unwrap_or_default();
                    let ok = r["subtype"] == "can_use_tool" && !tool.is_empty();
                    // Cancelled while an earlier request was on the phone.
                    if held.iter().any(|next| cancels(next, &m)) {
                        continue;
                    }
                    let response = if ok {
                        let request = Request::tool(tool, &r["input"]);
                        let answer = {
                            let ask = self.ask(request.clone());
                            tokio::pin!(ask);
                            loop {
                                let next: Value = tokio::select! {
                                    // Ask first, so a cancellation always finds the question.
                                    biased;
                                    answer = &mut ask => break Some(answer),
                                    next = p.read() => next?,
                                };
                                if cancels(&next, &m) {
                                    break None;
                                }
                                held.push_back(next)
                            }
                        };
                        // Settled by a hook. Claude no longer expects a reply.
                        let Some(answer) = answer else {
                            continue;
                        };
                        request.decision(&answer)
                    } else {
                        json!({"behavior":"deny","message":"Requires local confirmation"})
                    };
                    p.send(json!({"type":"control_response","response":{"subtype":"success","request_id":m["request_id"],"response":response}})).await?
                }
                "assistant" => {
                    if m["parent_tool_use_id"].is_null() {
                        self.model(&m["message"]["model"]);
                        let u = &m["message"]["usage"];
                        context = [
                            "input_tokens",
                            "cache_read_input_tokens",
                            "cache_creation_input_tokens",
                            "output_tokens",
                        ]
                        .iter()
                        .filter_map(|k| u[k].as_u64())
                        .sum();
                    }
                    for i in m["message"]["content"].as_array().into_iter().flatten() {
                        if i["type"] == "tool_use" {
                            let tool = i["name"].as_str().unwrap_or_default();
                            self.progress(&claude_step(tool, &i["input"]))
                        }
                    }
                }
                "rate_limit_event" => {
                    let limits = claude_limits(&m["rate_limit_info"]);
                    if !limits.is_empty() {
                        let _ = self.bus.send(Event::Limits("claude", limits));
                    }
                }
                "result" => {
                    let text = m["result"].as_str().unwrap_or("");
                    ensure!(
                        m["session_id"] == id && m["is_error"] != true && !text.trim().is_empty(),
                        "no reply"
                    );
                    self.save(&id)?;
                    let window = m["modelUsage"]
                        .as_object()
                        .into_iter()
                        .flatten()
                        .filter_map(|(_, u)| u["contextWindow"].as_u64())
                        .max();
                    if context > 0 {
                        self.usage(&json!(context), &json!(window))
                    }
                    return Ok(text.into());
                }
                _ => {}
            }
        }
    }
}
/// `queue` allows handing a message to the desktop app, whose answer then arrives as
/// a desktop notice.
pub async fn run(
    job: i64,
    s: Session,
    prompt: String,
    images: Vec<PathBuf>,
    bus: Bus,
    cancel: CancellationToken,
    queue: bool,
) {
    let turn = Turn { job, bus };
    turn.progress("");
    let work = async {
        if s.ai == "codex" {
            turn.codex(&s, &prompt, &images, cancel.clone(), queue)
                .await
        } else {
            turn.claude(&s, &prompt, &images)
                .await
                .map(|text| ("done", text))
        }
    };
    let r = tokio::select! {
    _=async{cancel.cancelled().await;tokio::time::sleep(Duration::from_millis(650)).await}=>None,
    out=timeout(Duration::from_secs(3600),work)=>out.ok()
    };
    let (state, text) = match r {
        _ if cancel.is_cancelled() || r.is_none() => (
            "cancelled",
            "已停止或逾時。請檢查已產生的變更。".to_string(),
        ),
        Some(Ok(output)) => output,
        Some(Err(e)) => {
            let reason: String = redact(&e.to_string()).chars().take(200).collect();
            (
                "failed",
                format!(
                    "未能取得結果，未自動重跑。請確認 CLI 登入、對話及工作目錄。\n\n原因：`{}`",
                    reason.replace('`', "'")
                ),
            )
        }
        None => unreachable!(),
    };
    let _ = turn.bus.send(Event::End(job, state.into(), text));
}
