//! Permission requests and questions that wait for an answer from the phone.
//! They come from CLIs started by the hub, or from a `PermissionRequest` hook in a
//! program on the computer. The hook leaves its payload in a folder and waits for a
//! reply file. No reply means no decision, so the computer keeps asking as usual.
use crate::{danger, store::Session};
use serde_json::{json, Value};
use std::{
    fs,
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    time::Duration,
};
use tokio::sync::oneshot;
use uuid::Uuid;

/// How long the phone may take. The hook itself waits slightly longer.
pub const LIMIT: Duration = Duration::from_secs(600);
/// Codex shows its own prompt only after the hook, so do not hold that up for long.
pub const SHORT: Duration = Duration::from_secs(120);

#[derive(Clone, Debug, PartialEq)]
pub enum Answer {
    Allow,
    Deny,
    /// Leave the decision to the computer.
    Leave,
    Picked(Vec<Vec<String>>),
}
#[derive(Clone, Debug)]
pub struct Choice {
    pub id: String,
    pub text: String,
    pub options: Vec<(String, String)>,
    pub multi: bool,
}
#[derive(Clone, Debug, Default)]
pub struct Request {
    /// One line in plain words.
    pub summary: String,
    /// The exact action. Never shortened: what is approved must be what is shown.
    pub detail: String,
    pub choices: Vec<Choice>,
    pub act: Act,
    input: Value,
}
/// What an ordinary action does. Everything else is asked about each time.
#[derive(Clone, Debug, Default)]
pub enum Act {
    Command(String),
    /// Files that are written, and whether any of them goes away.
    Files(Vec<String>, bool),
    Read(String),
    #[default]
    Other,
}
impl Act {
    fn tool(name: &str, input: &Value) -> Self {
        let field = |k: &str| input[k].as_str().unwrap_or_default().to_string();
        let act = match name {
            "Bash" => Self::Command(field("command")),
            "apply_patch" => {
                let text = field("command");
                let (files, removed) = danger::patch(&text);
                Self::Files(files.into_iter().map(String::from).collect(), removed)
            }
            "Write" | "Edit" | "MultiEdit" => Self::Files(vec![field("file_path")], false),
            "NotebookEdit" => Self::Files(vec![field("notebook_path")], false),
            "Read" => Self::Read(field("file_path")),
            "Glob" | "Grep" => Self::Read(field("path")),
            "WebFetch" | "WebSearch" => Self::Read(String::new()),
            _ => Self::Other,
        };
        match &act {
            Self::Command(text) if text.trim().is_empty() => Self::Other,
            Self::Files(files, _) if files.is_empty() || files.iter().any(String::is_empty) => {
                Self::Other
            }
            _ => act,
        }
    }
}
impl Request {
    /// What to point out about this action, for a program that works in `cwd`.
    pub fn danger(&self, cwd: &Path) -> Option<&'static str> {
        match &self.act {
            Act::Command(text) => danger::command(text),
            Act::Files(files, removed) => {
                danger::files(cwd, files.iter().map(String::as_str), *removed)
            }
            Act::Read(file) => danger::read(file),
            Act::Other => None,
        }
    }
    /// Whether a trusted conversation may do this without asking.
    pub fn routine(&self, cwd: &Path) -> bool {
        self.choices.is_empty() && !matches!(self.act, Act::Other) && self.danger(cwd).is_none()
    }
    pub fn action(summary: &str, detail: &str) -> Self {
        Self {
            summary: summary.into(),
            detail: detail.trim_end().into(),
            ..Self::default()
        }
    }
    /// A tool call as Claude Code and the Codex hook describe it.
    pub fn tool(name: &str, input: &Value) -> Self {
        let field = |k: &str| input[k].as_str().unwrap_or_default();
        let lines = |mark: &str, text: &str| -> String {
            text.lines().map(|l| format!("{mark}{l}\n")).collect()
        };
        let path = [field("file_path"), field("notebook_path")].concat();
        let (summary, detail) = match name {
            "AskUserQuestion" => {
                let choices = choices(&input["questions"]);
                if !choices.is_empty() {
                    return Self {
                        choices,
                        input: input.clone(),
                        ..Self::default()
                    };
                }
                ("回答問題".into(), String::new())
            }
            "Bash" if !field("command").is_empty() => {
                let why = field("description").trim();
                let why = if why.is_empty() {
                    "執行指令".into()
                } else {
                    format!("執行指令，AI 的說明：{why}")
                };
                (why, field("command").into())
            }
            "apply_patch" if !field("command").is_empty() => {
                ("修改檔案".into(), field("command").into())
            }
            "Write" if !path.is_empty() => {
                (format!("寫入檔案 {path}"), lines("+ ", field("content")))
            }
            "Edit" if !path.is_empty() => {
                let all = if input["replace_all"] == true {
                    "（全部取代）"
                } else {
                    ""
                };
                (
                    format!("修改檔案 {path}{all}"),
                    lines("- ", field("old_string")) + &lines("+ ", field("new_string")),
                )
            }
            _ => match known(name) {
                // One plain value needs no field name next to a summary in words.
                Some(summary) => (
                    summary.into(),
                    input
                        .as_object()
                        .filter(|o| o.len() == 1)
                        .and_then(|o| o.values().next()?.as_str())
                        .unwrap_or_default()
                        .into(),
                ),
                None => (format!("使用工具 {name}"), String::new()),
            },
        };
        // Anything not spelled out above is shown as is.
        let detail = if detail.trim().is_empty() {
            serde_json::to_string_pretty(input).unwrap_or_default()
        } else {
            detail
        };
        Self {
            input: input.clone(),
            act: Act::tool(name, input),
            ..Self::action(&summary, &detail)
        }
    }
    /// Questions asked by Codex. Secrets are never typed into a chat.
    pub fn codex(questions: &Value) -> Option<Self> {
        let list = questions.as_array()?;
        let choices = choices(questions);
        (choices.len() == list.len()
            && !list.is_empty()
            && list.iter().all(|q| q["isSecret"] != true))
        .then(|| Self {
            choices,
            ..Self::default()
        })
    }
    /// Decision in the form Claude Code expects.
    pub fn decision(&self, answer: &Answer) -> Value {
        match answer {
            Answer::Allow => json!({"behavior":"allow","updatedInput":self.input}),
            Answer::Picked(picked) => {
                let mut input = self.input.clone();
                input["answers"] = self
                    .choices
                    .iter()
                    .zip(picked)
                    .map(|(c, p)| (c.id.clone(), json!(p.join(", "))))
                    .collect::<serde_json::Map<_, _>>()
                    .into();
                json!({"behavior":"allow","updatedInput":input})
            }
            _ => json!({"behavior":"deny","message":"使用者未在手機上同意"}),
        }
    }
    pub fn codex_answers(&self, answer: &Answer) -> Value {
        let mut out = serde_json::Map::new();
        if let Answer::Picked(picked) = answer {
            for (c, p) in self.choices.iter().zip(picked) {
                out.insert(c.id.clone(), json!({"answers":p}));
            }
        }
        json!({"answers":out})
    }
}
/// Common tools in plain words. Only exact names, so another server cannot pose as one.
fn known(name: &str) -> Option<&'static str> {
    Some(match name {
        "WebFetch" => "讀取網頁",
        "WebSearch" => "搜尋網路",
        "mcp__ccd_directory__change_directory" => "切換工作資料夾",
        "mcp__ccd_directory__request_directory" => "加入工作資料夾",
        "mcp__ccd_session_mgmt__set_session_title" => "更改對話標題",
        "mcp__ccd_session_mgmt__archive_session" => "封存對話",
        "mcp__ccd_session_mgmt__delete_session" => "刪除對話",
        "mcp__computer-use__request_access" => "要求操作電腦上的 App",
        "mcp__computer-use__request_full_control" => "要求控制整個螢幕",
        _ => return None,
    })
}
fn choices(questions: &Value) -> Vec<Choice> {
    questions
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|q| {
            let text = q["question"].as_str().filter(|t| !t.trim().is_empty())?;
            Some(Choice {
                id: q["id"].as_str().unwrap_or(text).into(),
                text: text.into(),
                options: q["options"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|o| {
                        Some((
                            o["label"].as_str()?.to_string(),
                            o["description"].as_str().unwrap_or_default().to_string(),
                        ))
                    })
                    .collect(),
                multi: q["multiSelect"] == true,
            })
        })
        .collect()
}

/// Where an answer goes.
pub enum Reply {
    Job(Option<oneshot::Sender<Answer>>),
    Hook(HookReply),
}
pub struct HookReply {
    ai: String,
    base: PathBuf,
    done: bool,
}
impl Reply {
    /// The program stopped waiting, or was answered on the computer.
    pub fn closed(&self) -> bool {
        match self {
            Self::Job(tx) => tx.as_ref().is_none_or(|tx| tx.is_closed()),
            Self::Hook(h) => !h.base.exists(),
        }
    }
    pub fn send(&mut self, request: &Request, answer: Answer) {
        match self {
            Self::Job(tx) => {
                if let Some(tx) = tx.take() {
                    let _ = tx.send(answer);
                }
            }
            Self::Hook(h) => {
                let decision = match &answer {
                    Answer::Leave => None,
                    // Codex refuses decisions that carry any further field.
                    Answer::Allow => Some(json!({"behavior":"allow"})),
                    Answer::Picked(_) if h.ai != "claude" => None,
                    _ => Some(request.decision(&answer)),
                };
                h.write(decision)
            }
        }
    }
}
impl HookReply {
    fn write(&mut self, decision: Option<Value>) {
        self.done = true;
        if !self.base.exists() {
            return;
        }
        let text = decision
            .map(|d| {
                json!({"hookSpecificOutput":{"hookEventName":"PermissionRequest","decision":d}})
                    .to_string()
            })
            .unwrap_or_default();
        let tmp = suffix(&self.base, ".tmp");
        if fs::write(&tmp, text).is_ok() {
            let _ = fs::rename(&tmp, suffix(&self.base, ".reply"));
        }
    }
}
impl Drop for HookReply {
    fn drop(&mut self) {
        if !self.done {
            self.write(None)
        }
    }
}
fn suffix(base: &Path, end: &str) -> PathBuf {
    let mut name = base.as_os_str().to_owned();
    name.push(end);
    name.into()
}

pub struct Pending {
    pub session: Session,
    pub request: Request,
    pub reply: Reply,
    /// Codex decides this by itself and would not ask anyone on the computer either.
    pub reviewed: bool,
    pub record: Option<Record>,
}
/// Questions are told apart by their text alone, as details may be filled in later.
fn same(a: &Value, b: &Value) -> bool {
    let asked = |v: &Value| -> Option<Vec<String>> {
        let list = v["questions"].as_array()?;
        list.iter()
            .map(|q| q["question"].as_str().map(String::from))
            .collect()
    };
    a == b || asked(a).is_some_and(|q| Some(q) == asked(b))
}
/// Where Claude Code writes down how a request ended. It asks on the computer at the
/// same time, and does not stop the hook when it is answered there.
pub struct Record {
    path: PathBuf,
    tool: String,
    input: Value,
    /// Length of the transcript when the request came in, and when last looked at.
    start: u64,
    seen: u64,
}
impl Record {
    fn new(ai: &str, v: &Value) -> Option<Self> {
        let path = PathBuf::from(v["transcript_path"].as_str().filter(|_| ai == "claude")?);
        let start = fs::metadata(&path).ok()?.len();
        Some(Self {
            path,
            tool: v["tool_name"].as_str()?.into(),
            input: v["tool_input"].clone(),
            start,
            seen: start,
        })
    }
    /// Whether the request is over, and if so whether it was accepted.
    pub fn outcome(&mut self) -> Option<bool> {
        let len = fs::metadata(&self.path).ok()?.len();
        if len == self.seen {
            return None;
        }
        // The call itself may have been written shortly before the request.
        let from = self.start.saturating_sub(1 << 20);
        let mut file = fs::File::open(&self.path).ok()?;
        file.seek(SeekFrom::Start(from)).ok()?;
        let mut data = vec![];
        file.take(len.checked_sub(from)?)
            .read_to_end(&mut data)
            .ok()?;
        self.seen = len;
        let (mut at, mut call, mut end) = (from, None, None);
        for line in data.split_inclusive(|b| *b == b'\n') {
            let new = at >= self.start;
            at += line.len() as u64;
            let Ok(v) = serde_json::from_slice::<Value>(line) else {
                // Half written, so look again even if nothing is added to it.
                if new && !line.ends_with(b"\n") {
                    self.seen = 0
                }
                continue;
            };
            for part in v["message"]["content"].as_array().into_iter().flatten() {
                if v["type"] == "assistant"
                    && part["type"] == "tool_use"
                    && part["name"] == self.tool.as_str()
                    && same(&part["input"], &self.input)
                {
                    (call, end) = (part["id"].as_str().map(String::from), None)
                } else if new
                    && v["type"] == "user"
                    && part["type"] == "tool_result"
                    && call.is_some()
                    && part["tool_use_id"].as_str() == call.as_deref()
                {
                    end = Some(part["is_error"] != true)
                }
            }
        }
        end
    }
}
/// Whether the current turn has its approvals checked by Codex's own reviewer
/// (`approvals_reviewer = "auto_review"`). The hook runs before that reviewer, and its
/// payload does not mention it. Unknown counts as no, so the phone is asked.
fn reviewed(ai: &str, v: &Value) -> bool {
    let Some(path) = v["transcript_path"].as_str().filter(|_| ai == "codex") else {
        return false;
    };
    let Ok(mut file) = fs::File::open(path) else {
        return false;
    };
    let len = file.metadata().map_or(0, |m| m.len());
    // The turn's settings are written once at its start, so a long turn needs a longer look.
    for size in [1 << 20, 8 << 20, 64 << 20] {
        let mut data = vec![];
        let start = len.saturating_sub(size);
        if file.seek(SeekFrom::Start(start)).is_err()
            || (&mut file).take(size).read_to_end(&mut data).is_err()
        {
            return false;
        }
        let kind = b"\"turn_context\"";
        let last = data
            .split(|b| *b == b'\n')
            .rev()
            .filter(|l| l[..l.len().min(300)].windows(kind.len()).any(|w| w == kind))
            .filter_map(|l| serde_json::from_slice::<Value>(l).ok())
            .find(|l| l["type"] == "turn_context");
        if let Some(last) = last {
            return last["payload"]["approvals_reviewer"] == "auto_review";
        }
        if start == 0 {
            break;
        }
    }
    false
}
/// Take over the requests waiting in `dir`. Unusable ones go back to the computer.
pub fn collect(dir: &Path) -> Vec<Pending> {
    let mut files: Vec<PathBuf> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|f| f.path())
        .filter(|p| p.extension().is_some_and(|e| e == "json"))
        .collect();
    files.sort();
    let mut out = vec![];
    for file in files {
        let data = fs::read(&file).unwrap_or_default();
        if fs::remove_file(&file).is_err() {
            continue;
        }
        let name = file.file_name().unwrap_or_default().to_string_lossy();
        let Some(ai) = ["codex", "claude"]
            .into_iter()
            .find(|ai| name.starts_with(&format!("{ai}.")))
        else {
            continue;
        };
        let reply = Reply::Hook(HookReply {
            ai: ai.into(),
            base: file.with_extension(""),
            done: false,
        });
        let Ok(v) = serde_json::from_slice::<Value>(&data) else {
            continue;
        };
        let (Some(id), Some(cwd), Some(tool)) = (
            v["session_id"]
                .as_str()
                .filter(|id| Uuid::parse_str(id).is_ok()),
            v["cwd"].as_str().map(PathBuf::from),
            v["tool_name"].as_str(),
        ) else {
            continue;
        };
        if !cwd.is_absolute() {
            continue;
        }
        out.push(Pending {
            session: Session::new(ai, cwd, Some(id.into()), String::new(), 0),
            request: Request::tool(tool, &v["tool_input"]),
            reply,
            reviewed: reviewed(ai, &v),
            record: Record::new(ai, &v),
        })
    }
    out
}

/// Seconds since the keyboard or mouse was last used.
#[cfg(target_os = "macos")]
pub fn idle() -> f64 {
    #[link(name = "ApplicationServices", kind = "framework")]
    extern "C" {
        fn CGEventSourceSecondsSinceLastEventType(state: i32, event: u32) -> f64;
    }
    // Hardware events of any type.
    unsafe { CGEventSourceSecondsSinceLastEventType(1, u32::MAX) }
}
#[cfg(not(target_os = "macos"))]
pub fn idle() -> f64 {
    f64::MAX
}
