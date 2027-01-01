//! Messages, commands, pictures and buttons from the phone.
use super::*;

const LATE: &str = "訊息已超過 10 分鐘，未執行。請重新傳送。";

impl Hub {
    /// Remove a menu. Works on any age of menu, including after a restart.
    pub(super) async fn close(&self, q: &Value) -> Result<()> {
        self.acknowledge(q, "");
        let Some(mid) = q["message"]["message_id"].as_i64() else {
            return Ok(());
        };
        let gone = self
            .api
            .call(
                "deleteMessage",
                json!({"chat_id":self.b.owner,"message_id":mid}),
            )
            .await;
        match gone {
            // Telegram only deletes recent messages. Drop the buttons of older ones.
            Err(e) if rejected(&e) => match self.api.edit(&self.b, mid, "已關閉", vec![]).await {
                Err(e) if rejected(&e) => Ok(()),
                done => done,
            },
            done => done.map(|_| ()),
        }
    }
    pub(super) async fn click(&mut self, ai: &str, q: &Value) -> Result<()> {
        let key = q["data"].as_str().unwrap_or_default();
        if key == CLOSE {
            return self.close(q).await;
        }
        if key == REFRESH {
            return self.refresh(Some(ai), q).await;
        }
        if let Some(id) = key.strip_prefix(DISTRUST) {
            return self.distrust(Some(ai), q, id).await;
        }
        if let Some(id) = key.strip_prefix(AGAIN).and_then(|id| id.parse().ok()) {
            return self.again(ai, q, id).await;
        }
        let valid = self.buttons.get(key).is_some_and(|b| {
            b.ai == ai
                && b.expires > Instant::now()
                && b.action.question().is_none_or(|k| {
                    self.questions
                        .get(k)
                        .is_some_and(|q| q.expires > Instant::now() && !q.reply.closed())
                })
        });
        self.acknowledge(
            q,
            if valid {
                "已收到"
            } else {
                "按鈕已失效"
            },
        );
        if !valid {
            return Ok(());
        }
        let action = self.buttons.remove(key).unwrap().action;
        let done = self.press(ai, q, action.clone()).await;
        if done.is_err() {
            // Still on screen, so it must keep working.
            let expires = Instant::now() + Duration::from_secs(300);
            let ai = ai.into();
            let button = Button {
                ai,
                expires,
                action,
            };
            self.buttons.insert(key.into(), button);
        }
        done
    }
    /// Run a task that came too late or was interrupted.
    async fn again(&mut self, ai: &str, q: &Value, id: i64) -> Result<()> {
        let Some(s) = self.db.offered(id).filter(|s| s.ai == ai) else {
            self.acknowledge(q, "按鈕已失效，請重新傳送訊息");
            return Ok(());
        };
        // The button stays for these, as they pass.
        if self.paused() {
            self.acknowledge(q, "已暫停新任務");
            return Ok(());
        }
        if self.shared(&s) {
            self.acknowledge(q, "同一目錄有任務執行中，做完再按一次");
            return Ok(());
        }
        self.acknowledge(q, "已收到");
        if let Some(why) = self.unfit(&s) {
            return self.say(ai, &why).await;
        }
        if self.db.again(id)? {
            self.receipts.insert(id, (Instant::now(), None));
            if let Some(mid) = q["message"]["message_id"].as_i64() {
                // Only looks. The task is on its way.
                let _ = self.api.edit(&self.b, mid, "▶️ 已開始執行", vec![]).await;
            }
        }
        Ok(())
    }
    /// Whether another conversation is at work in the same folder.
    fn shared(&self, s: &Session) -> bool {
        self.running
            .values()
            .any(|j| j.s.id != s.id && j.s.cwd == s.cwd)
    }
    /// Why a conversation cannot take a task, if so.
    fn unfit(&self, s: &Session) -> Option<String> {
        if s.native.as_ref().is_some_and(|id| {
            !self.kept(&s.ai, id) || (s.ai == "claude" && self.removed(id, &self.claude.notes()))
        }) {
            return Some(format!(
                "「{}」已在電腦上刪除或封存，未執行。請用 /new 或 /history。",
                s.title
            ));
        }
        if !s.cwd.is_dir() && self.from_new(s) {
            let _ = private_dir(&s.cwd);
        }
        (!s.cwd.is_dir()).then(|| "工作目錄不存在，未執行。".into())
    }
    async fn press(&mut self, ai: &str, q: &Value, action: Action) -> Result<()> {
        match action {
            Action::Choose(s) => {
                if !s.cwd.is_dir() {
                    return self.say(ai, "工作目錄不存在，請重新選擇。").await;
                }
                let title = s.title.clone();
                let mut s = self.db.select(&s)?;
                if s.native.is_some() && s.title != title {
                    self.db.rename(&mut s, title)?
                }
                let mid = self
                    .api
                    .send(
                        &self.b,
                        ai,
                        &format!("{}\n已選取，請輸入下一則訊息。", s.label()),
                        vec![],
                    )
                    .await?;
                self.db.map(&s, mid, true)?
            }
            Action::Page(entries, n, h) => {
                let mid = q["message"]["message_id"].as_i64();
                self.page(ai, entries, n, h, mid).await?
            }
            Action::Progress(on) => {
                self.db
                    .set(&format!("{ai}progress"), if on { "1" } else { "0" })?;
                let text = format!(
                    "顯示模式：{} 已設定 ✔️",
                    if on { "精簡進度" } else { "只看結果" }
                );
                if let Some(mid) = q["message"]["message_id"].as_i64() {
                    match self.api.edit(&self.b, mid, &text, vec![]).await {
                        // Only a refused edit (deleted or too old) needs a new message.
                        Err(e) if rejected(&e) => {}
                        done => return done,
                    }
                }
                self.say(ai, &text).await?
            }
            Action::Parallel(id, s, mid, text) => {
                if self.paused() {
                    return self.say(ai, "已暫停新任務。").await;
                }
                self.db.enqueue(id, &s, mid, &text)?;
                self.receipts.insert(id, (Instant::now(), None));
            }
            Action::Stop(id) => {
                if let Some(job) = self.running.get(&id) {
                    job.cancel.cancel()
                } else if self.db.queued()?.iter().any(|j| j.0 == id) {
                    self.db.finish(id, "cancelled", "已取消排隊任務", "")?;
                    self.clear(id)
                }
            }
            Action::Now(id) => {
                self.forced.insert(id);
            }
            Action::Reply(k, answer) => self.settle(&k, answer).await,
            Action::Trust(k) => self.trust(&k).await,
            Action::Pick(k, step, n) => {
                let Some(q) = self.questions.get_mut(&k) else {
                    return Ok(());
                };
                if q.picked.len() != step {
                    return Ok(());
                }
                if q.request.choices[step].multi {
                    let before = q.marked.clone();
                    if let Some(at) = q.marked.iter().position(|m| *m == n) {
                        q.marked.remove(at);
                    } else {
                        q.marked.push(n);
                        q.marked.sort()
                    }
                    let shown = self.show_question(&k).await;
                    if let (Err(_), Some(q)) = (&shown, self.questions.get_mut(&k)) {
                        q.marked = before
                    }
                    shown?
                } else {
                    let label = q.request.choices[step].options[n].0.clone();
                    self.answer(&k, vec![label]).await?
                }
            }
            Action::Next(k, step) => {
                let Some(q) = self.questions.get(&k) else {
                    return Ok(());
                };
                if q.picked.len() != step {
                    return Ok(());
                }
                let options = &q.request.choices[step].options;
                let labels = q.marked.iter().map(|n| options[*n].0.clone()).collect();
                self.answer(&k, labels).await?
            }
        }
        Ok(())
    }
    pub(super) async fn tasks(&mut self, ai: &str) -> Result<()> {
        let items = {
            let mut q=self.db.0.prepare("SELECT j.id,s.title FROM jobs j JOIN sessions s ON s.id=j.sid WHERE s.ai=? AND j.state IN ('running','queued') ORDER BY j.id LIMIT 20")?;
            let items = q
                .query_map([ai], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            items
        };
        let rows = items
            .into_iter()
            .map(|(id, title)| {
                vec![self.button(ai, &format!("停止 #{id} {title}"), Action::Stop(id))]
            })
            .collect::<Vec<_>>();
        self.api
            .send(
                &self.b,
                ai,
                if rows.is_empty() {
                    "沒有執行中或排隊的任務"
                } else {
                    "點選要停止的任務"
                },
                rows,
            )
            .await?;
        Ok(())
    }
    /// Handle an update from Telegram. False means it should come again: the network failed
    /// before anything was started, so nothing runs twice.
    pub(crate) async fn receive(&mut self, id: i64, u: &Value) -> bool {
        let Err(e) = self.handle(u).await else {
            return true;
        };
        self.ui.status(trouble(&e));
        // Queuing a task moves the offset past its message, in one step.
        if self.offset() > id {
            return true;
        }
        self.forget(id, u);
        if self.tries.0 != id {
            self.tries = (id, 0)
        }
        self.tries.1 += 1;
        if brief(&e) && self.tries.1 < 3 {
            return false;
        }
        let (m, text) = if u["callback_query"].is_object() {
            let text = "⚠️ 剛才的按鈕沒有成功，請再按一次。";
            (&u["callback_query"]["message"], text)
        } else {
            (&u["message"], "⚠️ 這則訊息沒有執行，請再傳一次。")
        };
        let text = format!("{text}\n{}", trouble(&e));
        let (owner, reply) = (self.b.owner, m["message_id"].as_i64());
        let thread = m["message_thread_id"].as_i64();
        let mut told = self.api.hint(owner, thread, &text, reply).await;
        if told.as_ref().is_err_and(rejected) {
            told = self.api.hint(owner, None, &text, None).await
        }
        // Otherwise the owner would never hear of it. Not forever, as others wait behind.
        told.is_ok() || self.tries.1 >= 10
    }
    /// Drop what a failed attempt left behind, so that the next one starts afresh.
    fn forget(&mut self, id: i64, u: &Value) {
        if let Some(group) = u["message"]["media_group_id"].as_str() {
            let own = |job: Option<i64>| job.is_none_or(|job| job == id);
            if self.albums.get(group).is_some_and(|a| own(a.0)) {
                self.albums.remove(group);
            }
        }
        self.settling.remove(&id);
        if !self.images.as_os_str().is_empty() {
            let _ = std::fs::remove_dir_all(self.images.join(id.to_string()));
        }
    }
    /// A message or button outside the topics of the assistants, or `/start` anywhere.
    async fn outside(&mut self, u: &Value) -> Result<()> {
        let m = &u["message"];
        let text = m["text"].as_str().unwrap_or("").trim();
        if text.split_whitespace().next() == Some("/start")
            && m["chat"]["type"] == "private"
            && m["chat"]["id"] == self.b.owner
            && m["from"]["id"] == self.b.owner
        {
            self.api
                .notice(
                    self.b.owner,
                    &format!(
                        "✅ 這個帳號已配對。請進入 {} 話題傳送 /new 或 /history。",
                        self.b.agents.names()
                    ),
                )
                .await;
            return Ok(());
        }
        let owner = |from: &Value, chat: &Value| {
            self.b.owner > 0
                && chat["type"] == "private"
                && chat["id"] == self.b.owner
                && from["id"] == self.b.owner
        };
        let q = &u["callback_query"];
        if q["data"] == REFRESH && owner(&q["from"], &q["message"]["chat"]) {
            return self.refresh(None, q).await;
        }
        if q["data"] == DISTRUST && owner(&q["from"], &q["message"]["chat"]) {
            return self.distrust(None, q, "").await;
        }
        if !text.is_empty() && owner(&m["from"], &m["chat"]) {
            if text == "/status" {
                return self
                    .status(None, m["message_thread_id"].as_i64(), None)
                    .await;
            }
            self.api
                .hint(
                    self.b.owner,
                    m["message_thread_id"].as_i64(),
                    &format!(
                        "這裡不是已啟用的助理話題，訊息未執行。請到 {} 話題傳送。",
                        self.b.agents.names()
                    ),
                    None,
                )
                .await?;
        }
        Ok(())
    }
    async fn command(&mut self, ai: &str, text: &str) -> Result<()> {
        match text {
            "" => self.say(ai, "目前只接受文字和圖片。").await,
            "/new" => self.chat(ai).await,
            "/projects" => self.menu(ai, false).await,
            "/history" => self.menu(ai, true).await,
            "/stop" => self.tasks(ai).await,
            "/current" => {
                let label = self
                    .db
                    .resolve(ai, None)?
                    .map(|s| format!("{}\n{}", s.label(), s.cwd.display()))
                    .unwrap_or_else(|| "尚未選取對話".into());
                self.say(ai, &label).await
            }
            "/settings" => {
                let buttons = vec![
                    self.button(ai, "只看結果", Action::Progress(false)),
                    self.button(ai, "精簡進度", Action::Progress(true)),
                ];
                self.api
                    .send(&self.b, ai, "顯示模式", vec![buttons])
                    .await?;
                Ok(())
            }
            "/status" => self.status(Some(ai), Some(self.b.topic(ai)), None).await,
            "/help" => self.keys(ai).await,
            _ => self.say(ai, HELP).await,
        }
    }
    pub async fn handle(&mut self, u: &Value) -> Result<()> {
        let text = u["message"]["text"].as_str().unwrap_or("");
        let start = text.split_whitespace().next() == Some("/start");
        let Some((ai, m, cb)) = self.b.identify(u).filter(|_| !start) else {
            return self.outside(u).await;
        };
        if cb {
            return self.click(ai, &u["callback_query"]).await;
        }
        if !m["forum_topic_created"].is_null() || !m["forum_topic_edited"].is_null() {
            return Ok(());
        }
        // The computer was asleep or offline. What was meant then may not be wanted now.
        let late = now() - m["date"].as_i64().unwrap_or(0) > 600;
        let picture = images::incoming(m);
        let album = m["media_group_id"].as_str().filter(|_| picture.is_some());
        let text = m[if picture.is_some() { "caption" } else { "text" }]
            .as_str()
            .unwrap_or_default()
            .trim();
        if let Some(group) = album {
            if let Some((job, _)) = self.albums.get(group) {
                return match *job {
                    Some(job) => self.add_picture(ai, job, picture.unwrap(), text).await,
                    None => Ok(()),
                };
            }
            self.albums.retain(|_, a| a.1.elapsed().as_secs() < 3600);
            self.albums.insert(group.into(), (None, Instant::now()));
        }
        let text = KEYS
            .iter()
            .find(|key| key.0 == text && picture.is_none())
            .map_or(text, |key| key.1);
        if picture.is_none() && (text.is_empty() || text.starts_with('/')) {
            if late {
                return self.say(ai, LATE).await;
            }
            return self.command(ai, text).await;
        }
        let r = &m["reply_to_message"];
        // A typed answer to a question, rather than a new task.
        if let Some(k) = r["message_id"].as_i64().and_then(|mid| {
            self.questions
                .iter()
                .find(|(_, q)| q.mid == mid && q.ai == ai && !q.reply.closed())
                .map(|(k, _)| k.clone())
        }) {
            if late {
                return self.say(ai, LATE).await;
            }
            if self.questions[&k].request.choices.is_empty() {
                return self.say(ai, "請按訊息下方的按鈕決定。").await;
            }
            if picture.is_some() {
                return self.say(ai, "回答提問時只接受文字。").await;
            }
            return self.answer(&k, vec![text.into()]).await;
        }
        if !late && self.paused() {
            return self.say(ai, "已暫停新任務。").await;
        }
        let explicit = r.is_object() && r["forum_topic_created"].is_null();
        let reply = if explicit {
            r["message_id"].as_i64()
        } else {
            None
        };
        if !m["external_reply"].is_null()
            || (explicit && reply.is_none())
            || r["message_thread_id"]
                .as_i64()
                .is_some_and(|v| v != self.b.topic(ai))
        {
            return self
                .say(ai, "無法對應原訊息，未執行。請用 /history。")
                .await;
        }
        let Some(s) = self.db.resolve(ai, reply)? else {
            return self
                .say(
                    ai,
                    if explicit {
                        "原對話失效，請用 /history。"
                    } else {
                        "請先選 /new 或 /history。"
                    },
                )
                .await;
        };
        if let Some(why) = self.unfit(&s) {
            return self.say(ai, &why).await;
        }
        let (Some(id), Some(mid)) = (u["update_id"].as_i64(), m["message_id"].as_i64()) else {
            return Ok(());
        };
        let text = if let Some(picture) = picture {
            if !self.fetch(ai, id, picture).await? {
                return Ok(());
            }
            if let Some(group) = album {
                self.albums.insert(group.into(), (Some(id), Instant::now()));
                self.settling.insert(id, Instant::now() + SETTLE);
            }
            if text.is_empty() {
                LOOK
            } else {
                text
            }
        } else {
            text
        };
        if late {
            let why = "⏰ 這則訊息傳來時電腦睡著或沒有網路，已超過 10 分鐘，所以還沒執行。";
            self.db.postpone(id, &s, mid, text, why)?
        } else if self.shared(&s) {
            let b = self.button(ai, "仍要並行", Action::Parallel(id, s, mid, text.into()));
            self.api
                .send(
                    &self.b,
                    ai,
                    "同一目錄有任務執行中，同時修改可能衝突。",
                    vec![vec![b]],
                )
                .await?;
        } else {
            self.db.enqueue(id, &s, mid, text)?;
            self.receipts.insert(id, (Instant::now(), None));
        }
        Ok(())
    }
    /// Download a picture for a task. Says why if that is not possible.
    pub(super) async fn fetch(
        &mut self,
        ai: &str,
        job: i64,
        (file, size): (String, u64),
    ) -> Result<bool> {
        if size > images::LARGEST {
            self.say(
                ai,
                "圖片檔案太大，未執行。請改用「照片」方式傳送，Telegram 會自動壓縮。",
            )
            .await?;
            return Ok(false);
        }
        let saved = match self.api.download(&file).await {
            Ok(data) => images::save(&self.images, job, &data),
            Err(e) => Err(e),
        };
        if saved.is_err() {
            self.say(
                ai,
                "無法讀取這張圖片，未執行。請重新傳送 PNG、JPG、WebP 或 GIF。",
            )
            .await?
        }
        Ok(saved.is_ok())
    }
    /// A further picture of an album.
    pub(super) async fn add_picture(
        &mut self,
        ai: &str,
        job: i64,
        picture: (String, u64),
        text: &str,
    ) -> Result<()> {
        if self.running.contains_key(&job) {
            return self.say(ai, "有一張圖片太晚收到，沒有包含在任務中。").await;
        }
        if self.fetch(ai, job, picture).await? {
            self.settling.insert(job, Instant::now() + SETTLE);
        }
        if !text.is_empty() {
            self.db.0.execute(
                "UPDATE jobs SET prompt=?1 WHERE id=?2 AND state IN ('queued','late') AND prompt=?3",
                rusqlite::params![text, job, LOOK],
            )?;
        }
        Ok(())
    }
}
