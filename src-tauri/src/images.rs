//! Pictures in both directions: from the phone to a task, and from an answer to the phone.
use anyhow::{ensure, Result};
use base64::Engine;
use regex::Regex;
use serde_json::{json, Value};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::LazyLock,
    time::{Duration, SystemTime},
};

/// Claude refuses pictures over 5 MB, counted after encoding.
pub const LARGEST: u64 = 3_500_000;
pub const PER_ANSWER: usize = 10;
/// Starts the name of a folder with a drawing made into a picture.
pub const DRAWN: &str = "drawn-";
const KEEP: Duration = Duration::from_secs(7 * 86400);
/// Starts an outbox entry that holds the path of a picture instead of text.
const MARK: &str = "\u{1}image\n";

pub fn entry(path: &Path) -> String {
    format!("{MARK}{}", path.display())
}
pub fn path(entry: &str) -> Option<PathBuf> {
    entry.strip_prefix(MARK).map(PathBuf::from)
}
/// The line below a picture. A drawing is named like in the text of its answer.
pub fn caption(file: &Path) -> String {
    let drawn = file
        .parent()
        .and_then(Path::file_name)
        .is_some_and(|d| d.to_string_lossy().starts_with(DRAWN));
    let name = if drawn {
        file.file_stem()
    } else {
        file.file_name()
    };
    format!("🖼 {}", name.unwrap_or_default().to_string_lossy())
}
/// Judged by content, since names can be wrong.
fn kind(data: &[u8]) -> Option<&'static str> {
    match data {
        [0x89, b'P', b'N', b'G', ..] => Some("png"),
        [0xff, 0xd8, 0xff, ..] => Some("jpeg"),
        [b'G', b'I', b'F', b'8', ..] => Some("gif"),
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => Some("webp"),
        _ => None,
    }
}
fn is_picture(file: &Path) -> bool {
    use std::io::Read;
    let mut head = [0; 12];
    fs::File::open(file)
        .and_then(|mut f| f.read_exact(&mut head))
        .is_ok()
        && kind(&head).is_some()
}
/// File ID and size of the picture in a message.
pub fn incoming(m: &Value) -> Option<(String, u64)> {
    let file = m["photo"].as_array().and_then(|sizes| sizes.last()).or({
        let d = &m["document"];
        d["mime_type"]
            .as_str()
            .is_some_and(|t| t.starts_with("image/"))
            .then_some(d)
    })?;
    Some((
        file["file_id"].as_str()?.into(),
        file["file_size"].as_u64().unwrap_or(0),
    ))
}
/// Keep a picture for task `job` until the task has started and for a while after.
pub fn save(root: &Path, job: i64, data: &[u8]) -> Result<()> {
    let kind = kind(data);
    ensure!(
        kind.is_some() && data.len() as u64 <= LARGEST,
        "unsupported picture"
    );
    let dir = root.join(job.to_string());
    fs::create_dir_all(&dir)?;
    let n = fs::read_dir(&dir)?.count() + 1;
    fs::write(dir.join(format!("{n:02}.{}", kind.unwrap())), data)?;
    Ok(())
}
pub fn of(root: &Path, job: i64) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = fs::read_dir(root.join(job.to_string()))
        .into_iter()
        .flatten()
        .flatten()
        .map(|f| f.path())
        .collect();
    files.sort();
    files
}
pub fn clean(root: &Path) {
    for dir in fs::read_dir(root).into_iter().flatten().flatten() {
        let old = dir
            .metadata()
            .and_then(|m| m.modified())
            .is_ok_and(|t| t.elapsed().is_ok_and(|age| age > KEEP));
        let name = dir.file_name();
        let name = name.to_string_lossy();
        let ours = name.parse::<i64>().is_ok() || name.starts_with(DRAWN);
        if old && ours {
            let _ = fs::remove_dir_all(dir.path());
        }
    }
}
pub fn claude(prompt: &str, images: &[PathBuf]) -> Result<Value> {
    if images.is_empty() {
        return Ok(json!(prompt));
    }
    let mut out = vec![];
    for file in images {
        let data = fs::read(file)?;
        let media = format!("image/{}", kind(&data).unwrap_or("png"));
        let data = base64::engine::general_purpose::STANDARD.encode(data);
        out.push(json!({"type":"image","source":{"type":"base64","media_type":media,"data":data}}))
    }
    out.push(json!({"type":"text","text":prompt}));
    Ok(json!(out))
}
pub fn codex(prompt: &str, images: &[PathBuf]) -> Value {
    let mut out: Vec<Value> = images
        .iter()
        .map(|file| json!({"type":"localImage","path":file}))
        .collect();
    out.push(json!({"type":"text","text":prompt,"text_elements":[]}));
    json!(out)
}
/// For a channel that only takes text.
pub fn listed(prompt: &str, images: &[PathBuf]) -> String {
    let mut text = prompt.to_string();
    if !images.is_empty() {
        text += "\n\n附圖（請先開啟檢視）：";
        for file in images {
            text += &format!("\n- {}", file.display())
        }
    }
    text
}
fn changed(file: &Path, since: SystemTime) -> bool {
    fs::metadata(file)
        .and_then(|m| m.modified())
        .is_ok_and(|t| t >= since)
}
/// Pictures an answer refers to. Only files inside the project or in `made`, the folder
/// for pictures Codex generated in this conversation, may leave the computer.
pub fn mentioned(text: &str, cwd: &Path, made: Option<&Path>) -> Vec<PathBuf> {
    static RE: LazyLock<Regex> = LazyLock::new(|| {
        let end = r"\.(?:png|jpe?g|gif|webp)";
        Regex::new(&format!(
            r#"(?i)\]\(<?([^()<>\n]+?{end})>?(?:\s+"[^"\n]*")?\)|`([^`\n]+?{end})`|((?:file://|[~/.\w-])[^\s`"'()<>\[\]*，。、；：「」（）]*?{end})\b"#
        ))
        .unwrap()
    });
    let roots: Vec<PathBuf> = [Some(cwd), made]
        .into_iter()
        .flatten()
        .filter_map(|d| fs::canonicalize(d).ok())
        .collect();
    let mut out = vec![];
    for found in RE.captures_iter(text) {
        let Some(name) = (1..4).find_map(|n| found.get(n)) else {
            continue;
        };
        let name = name.as_str().trim();
        let name = name.strip_prefix("file://").unwrap_or(name);
        let name = name.replace("%20", " ");
        let file = match (name.strip_prefix("~/"), dirs::home_dir()) {
            (Some(rest), Some(home)) => home.join(rest),
            _ => cwd.join(&name),
        };
        // Resolves links and "..", so the check is about the real place.
        let Ok(file) = fs::canonicalize(file) else {
            continue;
        };
        if roots.iter().any(|r| file.starts_with(r))
            && file.is_file()
            && is_picture(&file)
            && !out.contains(&file)
        {
            out.push(file)
        }
    }
    out.truncate(PER_ANSWER);
    out
}
/// Pictures Codex generated since then, whether or not the answer names them.
pub fn generated(made: &Path, since: SystemTime) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = fs::read_dir(made)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|f| fs::canonicalize(f.path()).ok())
        .filter(|f| f.is_file() && changed(f, since) && is_picture(f))
        .collect();
    files.sort_by_key(|f| fs::metadata(f).and_then(|m| m.modified()).ok());
    files.truncate(PER_ANSWER);
    files
}
pub fn recent(files: Vec<PathBuf>, since: SystemTime) -> Vec<PathBuf> {
    files.into_iter().filter(|f| changed(f, since)).collect()
}
