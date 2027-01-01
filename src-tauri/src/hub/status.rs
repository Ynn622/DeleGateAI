//! The status message and the health check of the hooks.
use super::*;

pub(super) fn bar(left: i64) -> String {
    // Something left never looks like nothing left.
    let full = ((left + 5) / 10).clamp((left > 0) as i64, 10) as usize;
    "▰".repeat(full) + &"▱".repeat(10 - full)
}
/// Such as 1d 1h 1m, without the parts that are zero.
pub(super) fn countdown(seconds: i64) -> String {
    let m = (seconds / 60).max(1);
    [(m / 1440, "d"), (m / 60 % 24, "h"), (m % 60, "m")]
        .iter()
        .filter(|(n, _)| *n > 0)
        .map(|(n, unit)| format!("{n}{unit}"))
        .collect::<Vec<_>>()
        .join(" ")
}
impl Hub {
    /// Show the status, or renew it in the message `edit`. Outside the topics of the
    /// assistants, `ai` is None and all of them are listed.
    pub(super) async fn status(
        &mut self,
        ai: Option<&str>,
        thread: Option<i64>,
        edit: Option<i64>,
    ) -> Result<()> {
        let fresh = |id: &'static str| {
            let wanted = ai.is_none_or(|ai| ai == id) && self.b.agents.enabled(id);
            async move {
                if !wanted {
                    return None;
                }
                Some((id, agents::limits(id).await.ok()?))
            }
        };
        let (claude, codex) = tokio::join!(fresh("claude"), fresh("codex"));
        for (ai, limits) in [claude, codex].into_iter().flatten() {
            self.keep_limits(ai, &limits)?
        }
        let lines = match ai {
            Some(ai) => self.status_lines(ai, now())?,
            None => self.overview_lines(now())?,
        };
        let mut rows = vec![vec![json!({"text":"🔄 重新整理","callback_data":REFRESH})]];
        if !self.trusted.is_empty() {
            rows.push(vec![
                json!({"text":"全部恢復每次詢問","callback_data":DISTRUST}),
            ])
        }
        match self.api.list(&self.b, thread, &lines, rows, edit).await {
            // Telegram refuses an edit that changes nothing.
            Err(e) if edit.is_some() && rejected(&e) => Ok(()),
            done => done,
        }
    }
    pub(super) fn keep_limits(&self, ai: &str, limits: &[agents::Limit]) -> Result<()> {
        let text = json!([now(), limits]).to_string();
        self.db.set(&format!("limits{ai}"), &text)
    }
    /// Read how much is left now and then. The results come back as events.
    pub(super) fn watch_limits(&self) {
        if !self.check_hooks {
            return;
        }
        for ai in crate::ai::ALL.iter().map(|a| a.id) {
            if self.b.agents.enabled(ai) {
                let bus = self.bus.clone();
                tokio::spawn(async move {
                    if let Ok(limits) = agents::limits(ai).await {
                        let _ = bus.send(Event::Limits(ai, limits));
                    }
                });
            }
        }
    }
    /// Tell the owner when little is left: at 20 and at 10 percent, once per period.
    pub(super) async fn warn(&self, ai: &str, limits: &[agents::Limit]) -> Result<()> {
        let now = now();
        for (title, left, reset) in limits {
            let key = format!("warned{ai}{title}");
            let Some(level) = [10, 20].into_iter().find(|l| left <= l) else {
                if !self.db.meta(&key).is_empty() {
                    self.db.set(&key, "")?
                }
                continue;
            };
            let over = *reset > 0 && *reset <= now;
            let told = self.saved(&key);
            // The same period, although its end may be reported a little differently.
            let same = told[0].as_i64().is_some_and(|at| (at - reset).abs() < 1800);
            if over || (same && told[1].as_i64().is_some_and(|l| l <= level)) {
                continue;
            }
            let name = crate::ai::ALL
                .iter()
                .find(|a| a.id == ai)
                .map_or(ai, |a| a.name);
            let mut text = if *left > 0 {
                format!("⚠️ {name} 的 {title}剩 {left}%")
            } else {
                format!("⛔ {name} 的 {title}用完了")
            };
            if *reset > 0 {
                let wait = countdown(reset - now);
                text += &format!("\n↻ {wait} 後重置（{}）", self.db.clock(*reset)?)
            }
            self.say(ai, &text).await?;
            self.db.set(&key, &json!([reset, level]).to_string())?
        }
        Ok(())
    }
    /// Renew a status message after its button was pressed.
    pub(super) async fn refresh(&mut self, ai: Option<&str>, q: &Value) -> Result<()> {
        self.acknowledge(q, "已更新");
        match q["message"]["message_id"].as_i64() {
            Some(mid) => self.status(ai, None, Some(mid)).await,
            None => Ok(()),
        }
    }
    pub(crate) fn overview_lines(&self, now: i64) -> Result<Vec<(bool, String)>> {
        let mut out = vec![];
        for ai in crate::ai::ALL
            .iter()
            .filter(|a| self.b.agents.enabled(a.id))
        {
            let (lines, at) = self.limit_lines(ai.id, now)?;
            out.extend(lines);
            if let Some(at) = at {
                out.push((true, format!("Update Time{PLAIN}：{}", self.db.clock(at)?)))
            }
            // The next one starts after an empty line.
            out.push((false, String::new()))
        }
        out.extend(self.state_lines());
        Ok(out)
    }
    /// Lines of the status message. See `Api::list` for the bold parts.
    pub(crate) fn status_lines(&self, ai: &str, now: i64) -> Result<Vec<(bool, String)>> {
        let (mut out, at) = self.limit_lines(ai, now)?;
        if let Some(s) = self.db.resolve(ai, None)? {
            out.push((true, format!("\n💬 {}", s.folder())));
            out.push((false, s.title.chars().take(80).collect()));
            let v = self.saved(&format!("context{}", s.id));
            if let (Some(used), Some(size)) = (v[0].as_u64(), v[1].as_u64().filter(|s| *s > 0)) {
                let share = match used * 100 / size {
                    0 if used > 0 => "<1".into(),
                    n => n.min(100).to_string(),
                };
                out.push((
                    true,
                    format!(
                        "Context{PLAIN}：{}k / {}k (已用 {share}%)",
                        used / 1000,
                        size / 1000
                    ),
                ))
            }
        }
        out.push((
            true,
            format!(
                "\nUpdate Time{PLAIN}：{}",
                self.db.clock(at.unwrap_or(now))?
            ),
        ));
        out.extend(self.state_lines());
        Ok(out)
    }
    pub(super) fn saved(&self, key: &str) -> Value {
        serde_json::from_str(&self.db.meta(key)).unwrap_or_default()
    }
    /// What is left, and when that was read, which may be a while ago.
    pub(super) fn limit_lines(
        &self,
        ai: &str,
        now: i64,
    ) -> Result<(Vec<(bool, String)>, Option<i64>)> {
        let (icon, name) = crate::ai::ALL
            .iter()
            .find(|a| a.id == ai)
            .map_or(("", ai), |a| (a.icon, a.name));
        let mut out = vec![(true, format!("{icon} {name} 剩餘額度"))];
        let v = self.saved(&format!("limits{ai}"));
        let list = v[1].as_array().cloned().unwrap_or_default();
        for (n, l) in list.iter().enumerate() {
            let left = l[1].as_i64().unwrap_or(0).clamp(0, 100);
            let reset = l[2].as_i64().unwrap_or(0);
            let title = l[0].as_str().unwrap_or("額度").trim_end_matches("額度");
            let gap = if n > 0 { "\n" } else { "" };
            if reset > 0 && reset <= now {
                out.push((false, format!("{gap}{title}  已重置，等待新資料 ⚪")));
                out.push((false, format!("↻ {}", self.db.clock(reset)?)));
                continue;
            }
            let mark = match left {
                0..=10 => "🔴",
                11..=30 => "🟡",
                _ => "🟢",
            };
            out.push((
                false,
                format!("{gap}{title}  {}  {left}% {mark}", bar(left)),
            ));
            if reset > 0 {
                let wait = countdown(reset - now);
                out.push((false, format!("↻ {wait} ({})", self.db.clock(reset)?)))
            }
        }
        if list.is_empty() {
            out.push((false, "暫時讀不到，請稍後再試。".into()))
        }
        Ok((out, v[0].as_i64()))
    }
    pub(crate) fn state_lines(&self) -> Vec<(bool, String)> {
        let state = match (self.paused(), self.running.len()) {
            (true, 0) => "⏸ 已暫停新任務".to_string(),
            (true, n) => format!("⏸ 已暫停新任務 · {n} 個任務執行中"),
            (_, 0) => "🟢 已連線 · 閒置中".to_string(),
            (_, n) => format!("🟢 已連線 · {n} 個任務執行中"),
        };
        let mut out = vec![(false, state)];
        if !self.trusted.is_empty() {
            let n = self.trusted.len();
            out.push((false, format!("🔓 {n} 個對話自動允許一般操作")))
        }
        if let Some(until) = self.api.quiet() {
            if let Ok(at) = self.db.clock(until) {
                out.push((false, format!("🔕 安靜到 {at}")))
            }
        }
        for p in self.saved("health").as_array().into_iter().flatten() {
            out.push((false, format!("⚠️ {}", p.as_str().unwrap_or_default())))
        }
        out
    }
    /// Look for hooks that stopped working. The result comes back as an event.
    pub(super) fn check(&self) {
        if !self.check_hooks || !notify::wanted(&self.inbox) {
            return;
        }
        let (bus, on) = (self.bus.clone(), self.b.agents);
        tokio::spawn(async move {
            let missing = notify::missing(on);
            let mut found: Vec<String> = missing
                .iter()
                .map(|ai| {
                    let name = if *ai == "codex" {
                        "Codex"
                    } else {
                        "Claude Code"
                    };
                    format!("{name} 的通知與授權設定不見了，請在電腦上重新連線。")
                })
                .collect();
            if on.codex && !missing.contains(&"codex") {
                match agents::codex_trusts_hooks().await {
                    Ok(false) => found.push(
                        "Codex 還沒信任通知與授權設定。請在電腦的 Codex 輸入 /hooks，檢查後按信任。"
                            .into(),
                    ),
                    Ok(true) => {}
                    // Unknown is not the same as broken.
                    Err(_) => return,
                }
            }
            let _ = bus.send(Event::Health(found));
        });
    }
}
