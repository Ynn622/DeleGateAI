//! Everything a task or a turn on the computer sends to the phone: receipts, progress, answers and pictures.
use super::*;
use crate::drawing::{self, Drawing};
use crate::rich::chunks;

pub(super) fn refused(r: &Result<Vec<i64>>) -> bool {
    r.as_ref().is_err_and(rejected)
}
impl Hub {
    /// Show what the running tasks do, in one message each. The time goes on between steps.
    pub(crate) async fn show_progress(&mut self) {
        let due: Vec<i64> = self
            .running
            .iter()
            .filter(|(_, j)| {
                let wait = if j.fresh { 3 } else { 15 };
                (j.fresh || j.last.is_some())
                    && j.last.is_none_or(|t| t.elapsed().as_secs() >= wait)
                    && self.db.meta(&format!("{}progress", j.s.ai)) == "1"
            })
            .map(|(id, _)| *id)
            .collect();
        for id in due {
            let j = self.running.get_mut(&id).unwrap();
            j.fresh = false;
            j.last = Some(Instant::now());
            let seconds = j.started.elapsed().unwrap_or_default().as_secs();
            let (s, text) = (j.s.clone(), j.s.progress(seconds, &j.steps));
            let text = redact(&text);
            if let Some(mid) = self.receipts.get(&id).and_then(|r| r.1) {
                let _ = self.api.edit(&self.b, mid, &text, vec![]).await;
                continue;
            }
            let sent = match self.db.asked(id) {
                Some((mid, _)) => self.api.receipt(&self.b, &s.ai, &text, mid, vec![]).await,
                None => self.api.send(&self.b, &s.ai, &text, vec![]).await,
            };
            if let Ok(mid) = sent {
                self.receipts.insert(id, (Instant::now(), Some(mid)));
                let _ = self.db.map(&s, mid, false);
            }
        }
    }
    /// Say once why a task has not started.
    pub(super) async fn tell_waiting(&mut self) {
        let Ok(queued) = self.db.queued() else {
            return;
        };
        self.waiting.retain(|id| queued.iter().any(|j| j.0 == *id));
        self.forced.retain(|id| queued.iter().any(|j| j.0 == *id));
        for (id, sid, _) in queued {
            let Ok(s) = self.db.session(&sid) else {
                continue;
            };
            if self.running.values().any(|j| j.s.id == sid) || !self.busy(&s, id) {
                continue;
            }
            if self.waiting.insert(id) {
                let row = vec![
                    self.button(&s.ai, "不等了，直接執行", Action::Now(id)),
                    self.button(&s.ai, "取消", Action::Stop(id)),
                ];
                let text = format!(
                    "⏳ 已排隊 · {} · #{id}\n電腦上的 Claude 還在處理這個對話，做完會自動接著執行。",
                    s.place()
                );
                let _ = match self.db.asked(id) {
                    Some((mid, _)) => {
                        let text = redact(&text);
                        self.api
                            .receipt(&self.b, &s.ai, &text, mid, vec![row])
                            .await
                    }
                    None => self.api.send(&self.b, &s.ai, &text, vec![row]).await,
                };
            }
        }
    }
    /// What the Claude app drew for an answer, each with its place for the picture. The
    /// titles get the numbers that tell them apart on the phone.
    fn drawings(&self, s: &Session) -> Vec<(Drawing, PathBuf)> {
        let Some(native) = s.native.as_deref().filter(|_| s.ai == "claude") else {
            return vec![];
        };
        let root = self.sessions.with_file_name("projects");
        let mut found = agents::claude_drawings(&root, native);
        if !found.is_empty() {
            let _ = std::fs::create_dir_all(&self.images);
        }
        let dir = |d: &Drawing| self.images.join(format!("{}{}", images::DRAWN, d.id));
        // A folder that exists was dealt with after an earlier notice.
        found.retain(|d| std::fs::create_dir(dir(d)).is_ok());
        let named = |(n, mut d): (usize, Drawing)| {
            d.title = format!("圖 {}：{}", n + 1, redact(d.title.trim()));
            let file = dir(&d).join(format!("{}.png", d.title));
            (d, file)
        };
        found.into_iter().enumerate().map(named).collect()
    }
    /// Make the pictures. They follow the text of the answer.
    fn draw(&self, s: &Session, drawings: Vec<(Drawing, PathBuf)>, asked: bool) {
        let (bus, sid) = (self.bus.clone(), s.id.clone());
        tokio::spawn(async move {
            for (d, file) in drawings {
                let made = drawing::draw(&d, &file).await;
                let made = made.map(|_| file).map_err(|_| d.title);
                let _ = bus.send(Event::Drawn(sid.clone(), made, asked));
            }
        });
    }
    /// Queue the pictures that belong to an answer, right behind its text.
    pub(super) fn attach(
        &mut self,
        s: &Session,
        at: &Path,
        text: &str,
        since: SystemTime,
        asked: bool,
    ) -> Result<()> {
        let made = s
            .native
            .as_ref()
            .filter(|_| s.ai == "codex" && !self.pictures.as_os_str().is_empty())
            .map(|n| self.pictures.join(n));
        let mut files = images::mentioned(text, &s.cwd, made.as_deref());
        // Names may also be relative to the folder the assistant is at.
        if at != s.cwd && at.starts_with(&s.cwd) {
            for file in images::mentioned(text, at, None) {
                if !files.contains(&file) {
                    files.push(file)
                }
            }
            files.truncate(images::PER_ANSWER)
        }
        if !asked {
            files = images::recent(files, since)
        }
        if let Some(made) = made {
            for file in images::generated(&made, since) {
                if !files.contains(&file) {
                    files.push(file)
                }
            }
        }
        for file in files {
            let time = file.metadata().and_then(|m| m.modified()).ok();
            // Someone who asks on the phone may want to see a picture again.
            if self.shown.insert((file.clone(), time)) || asked {
                self.db.attach(s, &images::entry(&file), !asked)?
            }
        }
        Ok(())
    }
    /// Remove the receipt of a task, as its result says more.
    pub(super) fn clear(&mut self, id: i64) {
        if let Some((_, Some(mid))) = self.receipts.remove(&id) {
            let (api, owner) = (self.api.clone(), self.b.owner);
            tokio::spawn(async move {
                let _ = api
                    .call("deleteMessage", json!({"chat_id":owner,"message_id":mid}))
                    .await;
            });
        }
    }
    /// Confirm messages whose task takes a while. Most reach an open conversation sooner,
    /// and that is reported anyway.
    pub(crate) async fn confirm(&mut self) {
        let due: Vec<i64> = self
            .receipts
            .iter()
            // Those in `waiting` were told more than this already.
            .filter(|(id, r)| {
                r.1.is_none() && r.0.elapsed() > RECEIPT && !self.waiting.contains(id)
            })
            .map(|(id, _)| *id)
            .collect();
        for id in due {
            let Some((mid, _)) = self.db.asked(id) else {
                self.receipts.remove(&id);
                continue;
            };
            let (ai, text) = if let Some(j) = self.running.get(&id) {
                (j.s.ai.clone(), "📨 已收到，處理中")
            } else if let Some(s) = self.db.queued().ok().and_then(|q| {
                let sid = q.into_iter().find(|j| j.0 == id)?.1;
                self.db.session(&sid).ok()
            }) {
                (s.ai, "📨 已收到，排隊中")
            } else {
                self.receipts.remove(&id);
                continue;
            };
            match self.api.receipt(&self.b, &ai, text, mid, vec![]).await {
                Ok(card) => self.receipts.insert(id, (Instant::now(), Some(card))),
                // Only a courtesy, so there is no second try.
                Err(_) => self.receipts.remove(&id),
            };
        }
    }
    /// The phone message that a finished turn on the computer answers.
    pub(super) fn answered(&mut self, s: &Session) -> Option<i64> {
        let native = s.native.as_ref()?;
        let list = self.handed.get_mut(native)?;
        let at = if s.ai == "claude" {
            // Work that was already going on ends first, and answers something else.
            let root = self.sessions.with_file_name("projects");
            let asked = agents::claude_asked(&root, native)?;
            list.iter()
                .position(|(_, text)| asked.starts_with(text.trim()))?
        } else {
            0
        };
        let mid = list.drain(..=at).next_back().map(|(mid, _)| mid);
        if list.is_empty() {
            self.handed.remove(native);
        }
        mid
    }
    /// The project of a conversation, unless it is the one already known.
    pub(super) fn project(&self, s: &Session) -> Option<PathBuf> {
        let native = s.native.as_deref().filter(|_| s.ai == "claude")?;
        agents::claude_folder(&self.sessions.with_file_name("projects"), native)
            .filter(|dir| *dir != s.cwd)
    }
    /// Correct conversations that were stored with a folder Claude only passed through.
    pub(crate) fn relocate(&self) -> Result<()> {
        for mut s in self.db.known("claude")? {
            if let Some(dir) = self.project(&s) {
                self.db.relocate(&mut s, dir)?
            }
        }
        Ok(())
    }
    /// Take over the name shown on the computer. It may change at any time.
    pub(super) fn name(&self, s: &mut Session) -> Result<()> {
        let title = s.native.as_deref().and_then(|native| {
            if s.ai == "codex" {
                notify::codex_title(&self.pictures.with_file_name("session_index.jsonl"), native)
            } else {
                agents::claude_title(&self.sessions.with_file_name("projects"), native)
            }
        });
        match title {
            Some(title) => self.db.rename(s, redact(&title)),
            None => Ok(()),
        }
    }
    /// Queue notices for finished desktop turns. Returns whether there were any.
    pub(crate) fn desktop(&mut self) -> Result<bool> {
        let mut found = false;
        self.ended.retain(|_, t| t.elapsed().as_secs() < 20);
        for done in notify::collect(&self.inbox) {
            let mut s = done.session;
            if !self.b.agents.enabled(&s.ai) {
                continue;
            }
            let native = s.native.clone().unwrap_or_default();
            let asked = self.remote.remove(&native);
            // The turn is over, so its open requests were settled on the computer.
            for q in self.questions.values_mut() {
                if q.source == Source::Desktop(native.clone()) {
                    q.reply.send(&q.request, Answer::Leave);
                    q.over = true
                }
            }
            // Second guard: the hub's own turns normally never reach the inbox.
            let mut own = self.ended.contains_key(&native);
            for j in self.running.values() {
                own |= self.db.session(&j.s.id)?.native.as_deref() == Some(&native);
            }
            if own {
                continue;
            }
            let at = s.cwd.clone();
            s = self.db.select(&s)?;
            if let Some(dir) = self.project(&s) {
                self.db.relocate(&mut s, dir)?
            }
            self.name(&mut s)?;
            let reply = self.answered(&s);
            let drawings = self.drawings(&s);
            let mut text = redact(&done.text);
            if !drawings.is_empty() {
                let list: Vec<_> = drawings.iter().map(|(d, _)| &*d.title).collect();
                text += &format!("\n\n🖼 {}", list.join("  \n🖼 "))
            }
            for (n, part) in chunks(&text).iter().enumerate() {
                let text = s.report("done", n > 0, part, &done.model);
                self.db.announce(&s, &text, reply.filter(|_| n == 0))?;
            }
            let since = SystemTime::now() - Duration::from_secs(1800);
            self.attach(&s, &at, &done.text, since, asked)?;
            self.draw(&s, drawings, asked);
            found = true;
        }
        Ok(found)
    }
    pub(super) async fn hand_over(
        &mut self,
        id: i64,
        owner: i64,
        topic: Option<i64>,
        text: &str,
    ) -> Result<Vec<i64>> {
        if let Some((job, text)) = offer(text) {
            let row = json!([
                {"text":"▶️ 仍要執行","callback_data":format!("{AGAIN}{job}")},
                {"text":"不用了","callback_data":CLOSE}
            ]);
            let reply = self.db.reply(id);
            let mid = self.api.offer(owner, topic, text, reply, row).await?;
            return Ok(vec![mid]);
        }
        let Some(file) = images::path(text) else {
            let reply = self.db.reply(id);
            return self.api.deliver(owner, topic, text, reply).await;
        };
        // Moved, deleted, too large, or a connection too slow for it: say so instead of
        // holding back every later answer.
        let usable = file
            .metadata()
            .is_ok_and(|m| m.is_file() && m.len() <= 50_000_000);
        if usable && self.failures.get(&id).is_none_or(|n| *n < 3) {
            let result = self.api.picture(owner, topic, &file).await;
            match &result {
                Err(e) if refusal(e).is_none() => *self.failures.entry(id).or_default() += 1,
                Err(e) if refusal(e).is_some_and(|r| r.code == 413) => {
                    self.failures.insert(id, 3);
                }
                _ => {}
            }
            return result;
        }
        let name = file.file_name().unwrap_or_default().to_string_lossy();
        let text = format!("🖼 圖片無法傳送，請在電腦上查看：`{name}`");
        self.api.deliver(owner, topic, &text, None).await
    }
    pub(crate) async fn flush(&mut self) -> Result<()> {
        if Instant::now() < self.next_flush {
            return Ok(());
        }
        let mut after = 0;
        let mut sent = 0;
        while sent < 8 {
            let Some((id, sid, text, quiet)) = self.db.pending(after)? else {
                break;
            };
            after = id;
            if self.held.contains(&id) {
                continue;
            }
            let s = self.db.session(&sid)?;
            let (owner, topic) = (self.b.owner, self.b.topic(&s.ai));
            let mut result = self.hand_over(id, owner, Some(topic), &text).await;
            if refused(&result) {
                // Usually a deleted topic. Deliver outside it rather than block the rest.
                result = self.hand_over(id, owner, None, &text).await;
            }
            if refused(&result) && images::path(&text).is_some() {
                // Telegram will not take this picture. Mention it by name instead.
                self.failures.insert(id, 3);
                result = self.hand_over(id, owner, Some(topic), &text).await;
            }
            if refused(&result) {
                self.held.insert(id);
                self.ui.status("有結果無法送達，重新連線後會再試");
                continue;
            }
            match result {
                Ok(mids) => self.db.delivered(id, &s, &mids, quiet)?,
                Err(e) => {
                    if let Some(r) = refusal(&e) {
                        self.next_flush =
                            Instant::now() + Duration::from_secs(r.retry_after.max(60));
                    }
                    return Err(e);
                }
            }
            sent += 1;
        }
        Ok(())
    }
}
