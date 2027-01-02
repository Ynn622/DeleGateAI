use crate::{
    rich::chunks,
    telegram::{now, redact},
};
use anyhow::Result;
use rusqlite::{params, Connection, OptionalExtension, Row};
use std::path::{Path, PathBuf};
use uuid::Uuid;

#[derive(Debug, Clone)]
pub struct Session {
    pub id: String,
    pub ai: String,
    pub cwd: PathBuf,
    pub title: String,
    pub native: Option<String>,
    pub touched: i64,
}
/// The part below a folder that was made for a conversation without a project, by the
/// Claude app (`…/Claude/scratch-workspaces/<id>/<id>/scratch-<date>`), by the Codex app
/// (`~/Documents/Codex/<date>/<name>`) or by `/new`
/// (`~/TelegramAIHub/chat-<date>`).
pub fn scratch(cwd: &Path) -> Option<PathBuf> {
    let home = dirs::home_dir()?;
    [
        (
            "Library/Application Support/Claude/scratch-workspaces",
            2,
            "scratch-",
        ),
        ("Documents/Codex", 1, ""),
        ("TelegramAIHub", 0, "chat-"),
    ]
    .into_iter()
    .find_map(|(base, skip, name)| {
        let mut parts = cwd
            .strip_prefix(home.join(base))
            .ok()?
            .components()
            .skip(skip);
        let own = parts.next()?.as_os_str().to_string_lossy();
        own.starts_with(name).then(|| parts.collect())
    })
}
impl Session {
    pub fn new(
        ai: &str,
        cwd: PathBuf,
        native: Option<String>,
        title: String,
        touched: i64,
    ) -> Self {
        Self {
            id: Uuid::new_v4().to_string(),
            ai: ai.into(),
            cwd,
            title,
            native,
            touched,
        }
    }
    pub fn project(&self) -> String {
        self.cwd
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .chars()
            .take(64)
            .collect()
    }
    /// Like `project`, but without the generated name of a scratch folder.
    pub fn folder(&self) -> String {
        if scratch(&self.cwd).is_some() {
            "無資料夾".into()
        } else {
            self.project()
        }
    }
    pub fn label(&self) -> String {
        let title: String = self.title.chars().take(80).collect();
        format!("{} · {title}", self.place())
    }
    fn name(&self) -> String {
        crate::ai::ALL
            .iter()
            .find(|ai| ai.id == self.ai)
            .map(|ai| format!("{} {}", ai.icon, ai.name))
            .unwrap_or_else(|| self.ai.clone())
    }
    pub fn place(&self) -> String {
        format!("{} · {}", self.name(), self.project())
    }
    /// Name of the conversation, or of its folder while it has none.
    fn heading(&self) -> String {
        let tail = |s: &str| s.len() == 6 && s.chars().all(|c| c.is_ascii_hexdigit());
        let made = ["Claude Code ", "Codex ", "對話 "]
            .iter()
            .any(|p| self.title.strip_prefix(p).is_some_and(tail));
        if made || self.title.trim().is_empty() || self.title == "新對話" {
            self.project()
        } else {
            self.title.chars().take(80).collect()
        }
    }
    /// The message for a finished task or turn. `model` is empty if unknown.
    pub fn report(&self, state: &str, more: bool, text: &str, model: &str) -> String {
        let (mark, word) = match state {
            // The sign says enough.
            "done" => ("✅", ""),
            "sent" => ("📨", " Sent"),
            "cancelled" => ("⏹", " Stopped"),
            _ => ("❌", " Failed"),
        };
        let word = format!("{word}{}", if more { "（續）" } else { "" });
        let folder = self.folder();
        // Everything but an answer is our own text.
        let (name, model) = (self.name(), crate::ai::model(model));
        let by = match state {
            "done" => {
                let (icon, name) = name.split_once(' ').unwrap_or_default();
                (icon, name, model.as_str())
            }
            _ => ("", "", ""),
        };
        crate::rich::report((mark, &word), &self.heading(), &folder, by, text)
    }
    /// The message for a task at work: its latest steps, the current one last.
    pub fn progress(&self, seconds: u64, steps: &[String]) -> String {
        const SHOWN: usize = 6;
        let time = match (seconds / 60, seconds % 60) {
            (0, s) => format!("{s} 秒"),
            (m, s) => format!("{m} 分 {s} 秒"),
        };
        let name: String = self.heading().chars().take(40).collect();
        let mut out = format!("⏳ {name} · {time}\n{}\n", self.asker());
        let hidden = steps.len().saturating_sub(SHOWN);
        if hidden > 0 {
            out += &format!("\n…前面還有 {hidden} 步")
        }
        for (n, step) in steps.iter().enumerate().skip(hidden) {
            let mark = if n + 1 == steps.len() { "▶" } else { "・" };
            out += &format!("\n{mark} {step}")
        }
        if steps.is_empty() {
            out += "\n▶ 思考中"
        }
        out
    }
    /// Like `place`, without the generated name of a scratch folder.
    pub fn asker(&self) -> String {
        if scratch(&self.cwd).is_some() {
            self.name()
        } else {
            self.place()
        }
    }
    fn row(r: &Row) -> rusqlite::Result<Self> {
        Ok(Self {
            id: r.get(0)?,
            ai: r.get(1)?,
            cwd: PathBuf::from(r.get::<_, String>(2)?),
            title: r.get(3)?,
            native: r.get(4)?,
            touched: r.get(5)?,
        })
    }
}
/// Starts an outbox entry that offers to run a task: its ID, a line break and the text.
const AGAIN: &str = "\u{1}again\n";
/// Task and text of such an entry.
pub fn offer(entry: &str) -> Option<(i64, &str)> {
    let (id, text) = entry.strip_prefix(AGAIN)?.split_once('\n')?;
    Some((id.parse().ok()?, text))
}
/// How long a task that did not run can still be started, in seconds.
const OFFERED: i64 = 86400;
pub struct Store(pub Connection);
impl Store {
    pub fn open(file: &Path) -> Result<Self> {
        let db = Connection::open(file)?;
        db.execute_batch(include_str!("schema.sql"))?;
        let db = Self(db);
        db.expire(now())?;
        Ok(db)
    }
    /// Forget the text of tasks that nobody started in time.
    pub fn expire(&self, now: i64) -> Result<()> {
        self.0.execute(
            "DELETE FROM meta WHERE key GLOB 'again[0-9]*' AND CAST(value AS INTEGER)<=?",
            [now - OFFERED],
        )?;
        self.0.execute(
            "UPDATE jobs SET prompt=NULL WHERE state IN ('late','interrupted') AND prompt IS NOT NULL
             AND NOT EXISTS(SELECT 1 FROM meta WHERE key='again'||jobs.id)",
            [],
        )?;
        Ok(())
    }
    /// The conversation of a task that did not run and can still be started.
    pub fn offered(&self, id: i64) -> Option<Session> {
        self.0
            .query_row(
                "SELECT s.* FROM jobs j JOIN sessions s ON s.id=j.sid WHERE j.id=? AND
                 j.state IN ('late','interrupted') AND j.prompt IS NOT NULL",
                [id],
                Session::row,
            )
            .ok()
    }
    /// Queue a task that did not run. True only once, however often the button is pressed.
    pub fn again(&self, id: i64) -> Result<bool> {
        let tx = self.0.unchecked_transaction()?;
        let found = tx.execute(
            "UPDATE jobs SET state='queued' WHERE id=? AND state IN ('late','interrupted') AND prompt IS NOT NULL",
            [id],
        )?;
        tx.execute("DELETE FROM meta WHERE key=?", [format!("again{id}")])?;
        tx.commit()?;
        Ok(found == 1)
    }
    /// A moment on this computer's clock, such as 1/6 08:32.
    pub fn clock(&self, at: i64) -> Result<String> {
        Ok(self.0.query_row(
            "select cast(strftime('%m',?1,'unixepoch','localtime') as integer)||'/'||
             cast(strftime('%d',?1,'unixepoch','localtime') as integer)||
             strftime(' %H:%M',?1,'unixepoch','localtime')",
            [at],
            |r| r.get(0),
        )?)
    }
    pub fn meta(&self, k: &str) -> String {
        self.0
            .query_row("SELECT value FROM meta WHERE key=?", [k], |r| r.get(0))
            .unwrap_or_default()
    }
    pub fn set(&self, k: &str, v: &str) -> Result<()> {
        self.0
            .execute("INSERT OR REPLACE INTO meta VALUES(?,?)", [k, v])?;
        Ok(())
    }
    /// Conversations from /new that wait to be shown in the Claude desktop app, and how
    /// often that was tried.
    pub fn imports(&self) -> Result<Vec<(String, u8)>> {
        let mut q = self.0.prepare(
            "SELECT substr(key,7),value FROM meta WHERE key LIKE 'import%' AND value IN ('0','1','2')",
        )?;
        let rows = q
            .query_map([], |r| Ok((r.get(0)?, r.get::<_, String>(1)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows
            .into_iter()
            .map(|(id, n)| (id, n.parse().unwrap_or(0)))
            .collect())
    }
    pub fn session(&self, id: &str) -> Result<Session> {
        Ok(self
            .0
            .query_row("SELECT * FROM sessions WHERE id=?", [id], Session::row)?)
    }
    pub fn select(&self, s: &Session) -> Result<Session> {
        self.0.execute(
            "INSERT OR IGNORE INTO sessions VALUES(?,?,?,?,?,?)",
            params![
                s.id,
                s.ai,
                s.cwd.to_string_lossy(),
                s.title,
                s.native,
                s.touched
            ],
        )?;
        Ok(self.0.query_row(
            "SELECT * FROM sessions WHERE ai=? AND (id=? OR native=?)",
            params![s.ai, s.id, s.native],
            Session::row,
        )?)
    }
    /// Forget a conversation that was never used.
    pub fn remove(&self, s: &Session) -> Result<()> {
        self.0
            .execute("DELETE FROM meta WHERE key=?", [format!("chat{}", s.id)])?;
        self.0.execute("DELETE FROM sessions WHERE id=?", [&s.id])?;
        Ok(())
    }
    pub fn map(&self, s: &Session, mid: i64, active: bool) -> Result<()> {
        self.0.execute(
            "INSERT OR IGNORE INTO messages VALUES(?,?,?,?)",
            params![s.ai, mid, s.id, active],
        )?;
        Ok(())
    }
    pub fn resolve(&self, ai: &str, reply: Option<i64>) -> Result<Option<Session>> {
        Ok(self.0.query_row("SELECT s.* FROM messages m JOIN sessions s ON s.id=m.sid AND s.ai=m.ai WHERE m.ai=?1 AND ((?2 IS NULL AND conversational=1) OR mid=?2) ORDER BY mid DESC LIMIT 1",params![ai,reply],Session::row).optional()?)
    }
    /// Conversations of an assistant that also exist on the computer.
    pub fn known(&self, ai: &str) -> Result<Vec<Session>> {
        let mut q = self
            .0
            .prepare("SELECT * FROM sessions WHERE ai=? AND native IS NOT NULL")?;
        let rows = q.query_map([ai], Session::row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
    pub fn relocate(&self, s: &mut Session, cwd: PathBuf) -> Result<()> {
        self.0.execute(
            "UPDATE sessions SET cwd=? WHERE id=?",
            params![cwd.to_string_lossy(), s.id],
        )?;
        s.cwd = cwd;
        Ok(())
    }
    pub fn rename(&self, s: &mut Session, title: String) -> Result<()> {
        self.0
            .execute("UPDATE sessions SET title=? WHERE id=?", [&title, &s.id])?;
        s.title = title;
        Ok(())
    }
    pub fn recent(&self, ai: &str) -> Result<Vec<Session>> {
        let mut q = self
            .0
            .prepare("SELECT * FROM sessions WHERE ai=? ORDER BY touched DESC LIMIT 30")?;
        let items = q
            .query_map([ai], Session::row)?
            .collect::<rusqlite::Result<_>>()?;
        Ok(items)
    }
    pub fn enqueue(&self, id: i64, s: &Session, mid: i64, prompt: &str) -> Result<()> {
        self.accept(id, s, mid, prompt, None)
    }
    /// Keep a task without running it, and say why, with a button to run it.
    pub fn postpone(&self, id: i64, s: &Session, mid: i64, prompt: &str, why: &str) -> Result<()> {
        self.accept(id, s, mid, prompt, Some(why))
    }
    fn accept(
        &self,
        id: i64,
        s: &Session,
        mid: i64,
        prompt: &str,
        postponed: Option<&str>,
    ) -> Result<()> {
        let tx = self.0.unchecked_transaction()?;
        let state = postponed.map_or("queued", |_| "late");
        tx.execute(
            "INSERT INTO jobs(id,sid,prompt,state,mid) VALUES(?,?,?,?,?)",
            params![id, s.id, prompt, state, mid],
        )?;
        if let Some(why) = postponed {
            self.announce(s, &format!("{AGAIN}{id}\n{why}"), Some(mid))?;
            self.set(&format!("again{id}"), &now().to_string())?;
        }
        self.map(s, mid, true)?;
        // A new conversation is called after its first question.
        let first = redact(prompt.trim().lines().next().unwrap_or_default());
        let mut title: String = first.chars().take(24).collect();
        if title.is_empty() {
            title = format!("對話 {}", s.id.chars().take(6).collect::<String>())
        } else if title.len() < first.len() {
            title.push('…')
        }
        tx.execute("UPDATE sessions SET touched=?,title=CASE WHEN title='新對話' THEN ? ELSE title END WHERE id=?",params![now()*1000,title,s.id])?;
        self.set(
            "offset",
            &(id + 1)
                .max(self.meta("offset").parse().unwrap_or(0))
                .to_string(),
        )?;
        tx.commit()?;
        Ok(())
    }
    pub fn queued(&self) -> Result<Vec<(i64, String, String)>> {
        let mut q = self
            .0
            .prepare("SELECT id,sid,prompt FROM jobs WHERE state='queued' ORDER BY id")?;
        let rows = q
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(rows)
    }
    pub fn finish(&self, id: i64, state: &str, text: &str, model: &str) -> Result<()> {
        let tx = self.0.unchecked_transaction()?;
        let (sid, mid): (String, Option<i64>) =
            tx.query_row("SELECT sid,mid FROM jobs WHERE id=?", [id], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })?;
        let s = self.session(&sid)?;
        tx.execute(
            "UPDATE jobs SET state=?,prompt=NULL WHERE id=?",
            params![state, id],
        )?;
        for (n, p) in chunks(&redact(text)).iter().enumerate() {
            tx.execute(
                "INSERT INTO outbox(sid,body,reply) VALUES(?,?,?)",
                params![
                    sid,
                    s.report(state, n > 0, p, model),
                    mid.filter(|_| n == 0)
                ],
            )?;
        }
        tx.commit()?;
        Ok(())
    }
    pub fn pending(&self, after: i64) -> Result<Option<(i64, String, String, bool)>> {
        Ok(self
            .0
            .query_row(
                "SELECT id,sid,body,quiet FROM outbox WHERE id>? ORDER BY id LIMIT 1",
                [after],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .optional()?)
    }
    pub fn attach(&self, s: &Session, entry: &str, quiet: bool) -> Result<()> {
        self.0.execute(
            "INSERT INTO outbox(sid,body,quiet) VALUES(?,?,?)",
            params![s.id, entry, quiet],
        )?;
        Ok(())
    }
    /// A quiet message can be replied to, but never becomes the current conversation.
    pub fn announce(&self, s: &Session, text: &str, reply: Option<i64>) -> Result<()> {
        self.0.execute(
            "INSERT INTO outbox(sid,body,quiet,reply) VALUES(?,?,1,?)",
            params![s.id, text, reply],
        )?;
        Ok(())
    }
    /// The message that a waiting answer replies to.
    pub fn reply(&self, id: i64) -> Option<i64> {
        self.0
            .query_row("SELECT reply FROM outbox WHERE id=?", [id], |r| r.get(0))
            .ok()
            .flatten()
    }
    /// The owner's message that started a task, and its text while the task is open.
    pub fn asked(&self, job: i64) -> Option<(i64, String)> {
        self.0
            .query_row(
                "SELECT mid,ifnull(prompt,'') FROM jobs WHERE id=? AND mid IS NOT NULL",
                [job],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .ok()
    }
    pub fn delivered(&self, id: i64, s: &Session, mids: &[i64], quiet: bool) -> Result<()> {
        let tx = self.0.unchecked_transaction()?;
        for mid in mids {
            self.map(s, *mid, !quiet)?;
        }
        tx.execute("DELETE FROM outbox WHERE id=?", [id])?;
        tx.commit()?;
        Ok(())
    }
}
/// The Unix time of a moment such as `2027-01-01T16:50:00+00:00`.
pub fn moment(text: &str) -> Option<i64> {
    Connection::open_in_memory()
        .ok()?
        .query_row("select unixepoch(?1)", [text], |r| r.get(0))
        .ok()?
}
/// A moment on this computer's clock, such as 15:30.
pub fn time_of_day(at: i64) -> Option<String> {
    Connection::open_in_memory()
        .ok()?
        .query_row(
            "select strftime('%H:%M',?1,'unixepoch','localtime')",
            [at],
            |r| r.get(0),
        )
        .ok()
}
