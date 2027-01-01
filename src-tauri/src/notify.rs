//! Optional notices for turns finished directly on the computer.
//! A `Stop` hook in each CLI drops its payload into `inbox`; the hub forwards it.
use crate::{store::Session, telegram::Agents};
use anyhow::{anyhow, ensure, Context, Result};
use serde_json::{json, Map, Value};
use std::{
    fs,
    io::{BufRead, Read, Write},
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};
use uuid::Uuid;

/// Set on CLIs started by the hub, whose results are delivered already.
pub const CHILD: &str = "TELEGRAM_AI_HUB";
const EVENTS: [&str; 2] = ["Stop", "PermissionRequest"];
const STALE: Duration = Duration::from_secs(3600);

pub struct Done {
    pub session: Session,
    /// The whole answer.
    pub text: String,
    /// The model that wrote it. Empty if unknown.
    pub model: String,
}

fn configs() -> Vec<(&'static str, PathBuf)> {
    let home = dirs::home_dir().unwrap_or_default();
    [
        ("claude", "CLAUDE_CONFIG_DIR", ".claude", "settings.json"),
        ("codex", "CODEX_HOME", ".codex", "hooks.json"),
    ]
    .into_iter()
    .map(|(ai, var, dir, file)| {
        let dir = std::env::var_os(var)
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(dir));
        (ai, dir.join(file))
    })
    .filter(|(_, file)| file.parent().is_some_and(Path::is_dir))
    .collect()
}
/// The script both hooks call, kept beside the inbox. CLI settings hold one short line
/// that stays the same across updates, so Codex does not ask for trust each time.
const SCRIPT: &str = "telegram-ai-hub.sh";
pub(crate) fn command(event: &str, ai: &str, inbox: &Path) -> String {
    let file = inbox.with_file_name(SCRIPT);
    let file = file.to_string_lossy().replace('\'', r"'\''");
    // A missing script must not look like a decision or an error.
    format!("sh '{file}' {event} {ai} || true")
}
pub(crate) fn hooks(ai: &str, inbox: &Path) -> [(&'static str, String, u64); 2] {
    [
        ("Stop", command("done", ai, inbox), 5),
        ("PermissionRequest", command("ask", ai, inbox), 630),
    ]
}
pub(crate) fn install_script(inbox: &Path) -> Result<()> {
    let file = inbox.with_file_name(SCRIPT);
    let text = include_bytes!("hook.sh");
    if fs::read(&file).is_ok_and(|now| now == text) {
        return Ok(());
    }
    // Replaced as a whole, since a hook may be running it. Only the user can access it.
    let mut tmp = tempfile::NamedTempFile::new_in(file.parent().context("data directory")?)?;
    tmp.write_all(text)?;
    tmp.as_file().sync_all()?;
    tmp.persist(file)?;
    Ok(())
}
pub fn ours(hook: &Value) -> bool {
    hook["command"].as_str().is_some_and(|c| c.contains(SCRIPT))
}
fn load(file: &Path) -> Result<Value> {
    let text = match fs::read_to_string(file) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(json!({})),
        Err(e) => return Err(e.into()),
    };
    if text.trim().is_empty() {
        return Ok(json!({}));
    }
    let v: Value = serde_json::from_str(&text)?;
    ensure!(v.is_object(), "unexpected settings");
    Ok(v)
}
fn has(file: &Path, event: &str) -> bool {
    load(file).is_ok_and(|v| {
        v["hooks"][event]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|g| g["hooks"].as_array())
            .flatten()
            .any(ours)
    })
}
fn installed(file: &Path) -> bool {
    has(file, "Stop")
}
/// Assistants whose hooks disappeared, for example after another tool's update.
pub fn missing(agents: Agents) -> Vec<&'static str> {
    configs()
        .into_iter()
        .filter(|(ai, file)| agents.enabled(ai) && !EVENTS.iter().all(|e| has(file, e)))
        .map(|(ai, _)| ai)
        .collect()
}
/// Add or remove only our own entry. Other tools' hooks keep content and order.
pub(crate) fn configure(file: &Path, wanted: &[(&str, String, u64)]) -> Result<()> {
    // Follow a symlinked settings file instead of replacing the link.
    let file = &fs::canonicalize(file).unwrap_or_else(|_| file.into());
    let before = load(file)?;
    let mut v = before.clone();
    let root = v.as_object_mut().ok_or_else(|| anyhow!("settings"))?;
    let hooks = root
        .entry("hooks")
        .or_insert_with(|| Value::Object(Map::new()))
        .as_object_mut()
        .ok_or_else(|| anyhow!("hooks"))?;
    for event in EVENTS {
        let entry = wanted.iter().find(|w| w.0 == event);
        let groups = hooks
            .entry(event)
            .or_insert_with(|| json!([]))
            .as_array_mut()
            .ok_or_else(|| anyhow!("{event}"))?;
        let current: Vec<&Value> = groups
            .iter()
            .filter_map(|g| g["hooks"].as_array())
            .flatten()
            .filter(|h| ours(h))
            .collect();
        // Runs on every connection. Leave a current entry in place: moving it would
        // shift other hooks, which Codex identifies by position.
        if entry.is_some_and(|w| current.len() == 1 && current[0]["command"] == w.1.as_str()) {
            continue;
        }
        // An entry with another path is updated where it is, for the same reason.
        if let (Some((_, command, timeout)), 1) = (entry, current.len()) {
            for h in groups
                .iter_mut()
                .filter_map(|g| g["hooks"].as_array_mut())
                .flatten()
            {
                if ours(h) {
                    h["command"] = json!(command);
                    h["timeout"] = json!(timeout)
                }
            }
            continue;
        }
        groups.retain_mut(|group| {
            let Some(list) = group["hooks"].as_array_mut() else {
                return true;
            };
            let had = list.len();
            list.retain(|h| !ours(h));
            !list.is_empty() || had == 0
        });
        if let Some((_, command, timeout)) = entry {
            groups.push(json!({"hooks":[{"type":"command","command":command,"timeout":timeout}]}));
        }
        if groups.is_empty() && before["hooks"][event] != json!([]) {
            hooks.shift_remove(event);
        }
    }
    if hooks.is_empty() {
        root.shift_remove("hooks");
    }
    if v == before {
        return Ok(());
    }
    let dir = file.parent().context("settings directory")?;
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    tmp.write_all(serde_json::to_string_pretty(&v)?.as_bytes())?;
    tmp.write_all(b"\n")?;
    if file.exists() {
        let mut backup = file.as_os_str().to_owned();
        backup.push(".telegramaihub.bak");
        fs::copy(file, backup)?;
        fs::set_permissions(tmp.path(), fs::metadata(file)?.permissions())?;
    }
    tmp.as_file().sync_all()?;
    tmp.persist(file)?;
    Ok(())
}
pub fn enabled() -> bool {
    configs().iter().any(|(_, file)| installed(file))
}
/// Whether answers written in the desktop app reach the phone.
pub fn reports(ai: &str) -> bool {
    configs()
        .iter()
        .any(|(a, file)| *a == ai && installed(file))
}
/// Notices are on by default. Switching them off is remembered here.
fn opt_out(inbox: &Path) -> PathBuf {
    inbox.with_file_name("notify.off")
}
pub(crate) fn wanted(inbox: &Path) -> bool {
    !opt_out(inbox).exists()
}
pub(crate) fn remember(on: bool, inbox: &Path) -> std::io::Result<()> {
    let file = opt_out(inbox);
    if !on {
        return fs::write(file, "");
    }
    match fs::remove_file(file) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}
/// Where Claude Code notes its open conversations.
pub fn claude_sessions() -> PathBuf {
    configs()
        .into_iter()
        .find(|(ai, _)| *ai == "claude")
        .map(|(_, file)| file.with_file_name("sessions"))
        .unwrap_or_default()
}
/// Where Codex puts the pictures it generates, one folder per conversation.
pub fn codex_pictures() -> PathBuf {
    configs()
        .into_iter()
        .find(|(ai, _)| *ai == "codex")
        .map(|(_, file)| file.with_file_name("generated_images"))
        .unwrap_or_default()
}
/// The last name Codex recorded for a conversation.
pub fn codex_title(index: &Path, id: &str) -> Option<String> {
    let data = fs::read(index).ok()?;
    data.split(|b| *b == b'\n')
        .filter_map(|line| serde_json::from_slice::<Value>(line).ok())
        .filter(|v| v["id"] == id)
        .filter_map(|v| Some(v["thread_name"].as_str()?.trim().to_string()))
        .rfind(|name| !name.is_empty())
}
/// Requests waiting for the phone. Without this folder the hook does nothing, so
/// switching the feature off needs no change to the CLI settings.
pub fn asks(inbox: &Path) -> PathBuf {
    inbox.with_file_name("ask")
}
fn no_approvals(inbox: &Path) -> PathBuf {
    inbox.with_file_name("approve.off")
}
pub fn approvals(inbox: &Path) -> bool {
    cfg!(unix) && !no_approvals(inbox).exists()
}
/// Prepare the folder on connecting, or follow the user's own choice.
pub fn set_approvals(on: bool, inbox: &Path) -> std::io::Result<()> {
    let off = no_approvals(inbox);
    let dir = asks(inbox);
    if on {
        if off.exists() {
            fs::remove_file(off)?
        }
        // Leftovers belong to hooks that nobody will answer any more.
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir)
    } else {
        fs::write(off, "")?;
        let _ = fs::remove_dir_all(dir);
        Ok(())
    }
}
/// Called once connected. Returns the assistants that could not be set up.
pub fn ensure_default(inbox: &Path, agents: Agents) -> Vec<&'static str> {
    if cfg!(unix) && wanted(inbox) {
        apply(true, inbox, agents)
    } else {
        vec![]
    }
}
/// The user's own choice. Returns the assistants that could not be updated.
pub fn toggle(on: bool, inbox: &Path, agents: Agents) -> Vec<&'static str> {
    if remember(on, inbox).is_err() {
        return vec!["codex", "claude"];
    }
    apply(on, inbox, agents)
}
/// Without remembering it as the user's choice.
pub fn apply(on: bool, inbox: &Path, agents: Agents) -> Vec<&'static str> {
    if on && (fs::create_dir_all(inbox).is_err() || install_script(inbox).is_err()) {
        return vec!["codex", "claude"];
    }
    let failed = configs()
        .into_iter()
        .filter(|(ai, file)| {
            // An assistant that is not selected gets no hook, and no trust prompt.
            let hooks = if on && agents.enabled(ai) {
                hooks(ai, inbox).to_vec()
            } else {
                vec![]
            };
            configure(file, &hooks).is_err()
        })
        .map(|(ai, _)| ai)
        .collect();
    if !on {
        // Holds only undelivered payloads written by our own hook.
        let _ = fs::remove_dir_all(inbox);
        let _ = fs::remove_dir_all(asks(inbox));
    }
    failed
}
/// Codex also runs internal reviewers and subagents. Those are not the user's turns.
fn internal(ai: &str, v: &Value) -> bool {
    if ai != "codex" {
        return false;
    }
    let mut line = String::new();
    v["transcript_path"]
        .as_str()
        .and_then(|p| fs::File::open(p).ok())
        .and_then(|f| {
            std::io::BufReader::new(f.take(4 << 20))
                .read_line(&mut line)
                .ok()
        });
    serde_json::from_str::<Value>(&line).is_ok_and(|m| m["payload"]["source"].is_object())
}
fn parse(ai: &str, data: &[u8]) -> Option<Done> {
    let v: Value = serde_json::from_slice(data).ok()?;
    let id = v["session_id"].as_str()?;
    // The ID later becomes a CLI argument.
    Uuid::parse_str(id).ok()?;
    let cwd = PathBuf::from(v["cwd"].as_str()?);
    if !cwd.is_absolute() || internal(ai, &v) {
        return None;
    }
    let mut text = v["last_assistant_message"]
        .as_str()
        .unwrap_or("")
        .trim()
        .to_string();
    if text.is_empty() {
        text = "（沒有文字回覆）".into()
    }
    let tail: String = id.chars().skip(id.len().saturating_sub(6)).collect();
    let name = if ai == "codex" {
        "Codex"
    } else {
        "Claude Code"
    };
    Some(Done {
        session: Session::new(
            ai,
            cwd,
            Some(id.into()),
            format!("{name} {tail}"),
            crate::telegram::now() * 1000,
        ),
        text,
        model: v["model"].as_str().unwrap_or_default().into(),
    })
}
/// Take finished turns out of the inbox, oldest first, one per conversation.
pub fn collect(inbox: &Path) -> Vec<Done> {
    let mut files: Vec<(SystemTime, PathBuf)> = fs::read_dir(inbox)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|f| Some((f.metadata().ok()?.modified().ok()?, f.path())))
        .collect();
    files.sort();
    let mut out: Vec<Done> = vec![];
    for (time, path) in files {
        let stale = time.elapsed().is_ok_and(|age| age > STALE);
        let ready = path.extension().is_some_and(|e| e == "json");
        if !ready && !stale {
            continue;
        }
        let data = fs::read(&path).unwrap_or_default();
        if fs::remove_file(&path).is_err() || stale {
            continue;
        }
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let Some(ai) = ["codex", "claude"]
            .into_iter()
            .find(|ai| name.starts_with(&format!("{ai}.")))
        else {
            continue;
        };
        if let Some(done) = parse(ai, &data) {
            out.retain(|d| d.session.native != done.session.native);
            out.push(done)
        }
    }
    out
}
