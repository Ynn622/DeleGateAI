//! Permission requests and questions on the phone, from tasks of ours and from the computer.
use super::*;

#[derive(Clone, PartialEq)]
pub(super) enum Source {
    Job(i64),
    /// A conversation in a program on the computer, by its native ID.
    Desktop(String),
}
pub(super) struct Question {
    pub(super) source: Source,
    pub(super) ai: String,
    pub(super) place: String,
    pub(super) cwd: PathBuf,
    pub(super) request: Request,
    pub(super) reply: Reply,
    pub(super) expires: Instant,
    pub(super) minutes: u64,
    pub(super) mid: i64,
    pub(super) picked: Vec<Vec<String>>,
    pub(super) marked: Vec<usize>,
    /// Settled elsewhere. Only the message is left to update.
    pub(super) over: bool,
    /// Answered on the computer, rather than dismissed there.
    answered: bool,
    record: Option<ask::Record>,
    /// What the message leaves out.
    pub(super) note: String,
    /// The hidden part could do something by itself, so the phone may not allow it.
    pub(super) blind: bool,
    /// Native ID of the conversation that asks, if it has one yet.
    pub(super) talk: String,
    danger: Option<&'static str>,
    routine: bool,
}
impl Question {
    pub(super) fn new(
        source: Source,
        (ai, place, cwd): (String, String, PathBuf),
        request: Request,
        reply: Reply,
        limit: Duration,
    ) -> Self {
        Self {
            talk: match &source {
                Source::Desktop(native) => native.clone(),
                Source::Job(_) => String::new(),
            },
            danger: request.danger(&cwd),
            routine: request.routine(&cwd),
            source,
            ai,
            place,
            cwd,
            request,
            reply,
            expires: Instant::now() + limit,
            minutes: limit.as_secs() / 60,
            mid: 0,
            picked: vec![],
            marked: vec![],
            over: false,
            answered: false,
            record: None,
            note: String::new(),
            blind: false,
        }
    }
    /// Message text and the UTF-16 range of the exact action.
    fn render(&self, state: Option<&str>) -> (String, (usize, usize)) {
        let len = |s: &str| s.encode_utf16().count();
        let r = &self.request;
        let mut text = match (state, r.choices.is_empty()) {
            (Some(state), _) => format!("{state} · {}\n", self.place),
            (None, true) => format!("🔐 需要你同意 · {}\n", self.place),
            (None, false) => format!("❓ AI 想問你 · {}\n", self.place),
        };
        if let Some(c) = r
            .choices
            .get(self.picked.len().min(r.choices.len().max(1) - 1))
        {
            if r.choices.len() > 1 && state.is_none() {
                text += &format!("第 {}/{} 題\n", self.picked.len() + 1, r.choices.len())
            }
            text += &format!("\n{}\n", redact(&c.text));
            for (label, about) in &c.options {
                let (label, about) = (redact(label), redact(about));
                text += &if about.is_empty() {
                    format!("\n• {label}")
                } else {
                    format!("\n• {label}：{about}")
                }
            }
            if state.is_none() {
                text += "\n\n按下方選項，或直接回覆這則訊息輸入答案。"
            }
            return (text, (0, 0));
        }
        if let Some(danger) = self.danger {
            text += &format!("⚠️ {danger}\n")
        }
        text += &format!("{}\n\n", r.summary);
        let code = (len(&text), len(&r.detail));
        text += &r.detail;
        let cwd = match scratch(&self.cwd) {
            Some(rest) if rest.as_os_str().is_empty() => "無資料夾".into(),
            Some(rest) => format!("無資料夾/{}", rest.display()),
            None => self.cwd.display().to_string(),
        };
        text += &format!("\n\n📁 {}", redact(&cwd));
        if state.is_none() {
            text += &self.note;
            text += &match self.source {
                Source::Job(_) => format!("\n⏳ {} 分鐘內沒回應會自動拒絕", self.minutes),
                Source::Desktop(_) => {
                    format!("\n⏳ {} 分鐘內沒回應，就留在電腦上處理", self.minutes)
                }
            }
        }
        (text, code)
    }
    /// Whether its conversation could be trusted with this. Call after `prepare`.
    fn trustable(&self) -> bool {
        // The button carries the ID, and Telegram allows 64 bytes.
        self.routine && !self.blind && (1..=50).contains(&self.talk.len())
    }
    /// Make the request fit for a chat: hide secrets and shorten what is too long.
    /// Returns the whole text if the message shows only a part of it, or `None` in
    /// place of all that if the phone cannot show it.
    fn prepare(&mut self) -> Option<Option<String>> {
        let len = |s: &str| s.encode_utf16().count();
        let fits = |q: &Self| len(&q.render(None).0) <= 3900;
        if !self.request.choices.is_empty() {
            let shown = self.request.choices.iter().all(|c| {
                let size = |o: &(String, String)| len(&o.0) + len(&o.1) + 4;
                c.options.len() <= 20
                    && len(&c.text) + c.options.iter().map(size).sum::<usize>() <= 3500
            });
            return shown.then_some(None);
        }
        let r = &mut self.request;
        let mut hidden = secrets(&r.summary);
        hidden.extend(secrets(&r.detail));
        if !hidden.is_empty() {
            // `token=x;rm` is hidden up to the next space, command included. The same goes
            // for the first word of the line after `token=`.
            self.blind = hidden
                .iter()
                .any(|h| h.contains([';', '|', '&', '`', '$', '<', '>', '(', '\n', '\r']));
            self.note = format!("\n⚠️ 有 {} 處疑似密碼或金鑰，已遮蔽", hidden.len());
            if self.blind {
                self.note += "。遮住的部分可能含有指令，要允許請到電腦上確認"
            }
        }
        (r.summary, r.detail) = (redact(&r.summary), redact(&r.detail));
        if fits(self) {
            return Some(None);
        }
        let r = &mut self.request;
        let whole = format!("{}\n\n{}", r.summary, r.detail);
        if whole.len() > 1 << 20 {
            return None;
        }
        // The end matters as much as the start: that is where a command can hide.
        let all: Vec<char> = r.detail.chars().collect();
        if all.len() > 1500 {
            let part = |c: &[char]| c.iter().collect::<String>();
            r.detail = format!(
                "{}\n\n…（中間省略 {} 字）…\n\n{}",
                part(&all[..1000]),
                all.len() - 1500,
                part(&all[all.len() - 500..])
            )
        }
        r.summary = crate::rich::clip(&r.summary, 300);
        self.note += "\n📄 內容太長，完整內容在上面的檔案，請先看過再決定";
        fits(self).then_some(Some(whole))
    }
}
impl Hub {
    /// Put a request in front of the owner, or hand it back at once.
    pub(super) async fn put(&mut self, mut q: Question) {
        let ready = q.prepare();
        if self.trusts(&q) {
            return q.reply.send(&q.request, Answer::Allow);
        }
        let ready = match ready {
            None => false,
            Some(None) => true,
            Some(Some(whole)) => {
                let caption = format!("📄 完整的授權內容 · {}", q.place);
                let send = self.api.document(&self.b, &q.ai, &caption, &whole);
                // Without the whole text nobody can decide on the phone.
                tokio::time::timeout(Duration::from_secs(20), send)
                    .await
                    .is_ok_and(|r| r.is_ok())
            }
        };
        if !ready {
            let (answer, text) = match q.source {
                Source::Job(_) => (
                    Answer::Deny,
                    "授權內容太長，手機上無法完整顯示，已拒絕。請在本機確認。",
                ),
                Source::Desktop(_) => (
                    Answer::Leave,
                    "有一項授權內容太長，手機上無法完整顯示，請到電腦上確認。",
                ),
            };
            q.reply.send(&q.request, answer);
            let _ = self.say(&q.ai, &format!("{}\n{text}", q.place)).await;
            return;
        }
        let k = Uuid::new_v4().to_string();
        self.questions.insert(k.clone(), q);
        if self.show_question(&k).await.is_err() {
            // Not on the phone, so nobody there can decide.
            if let Some(mut q) = self.questions.remove(&k) {
                q.reply.send(&q.request, Answer::Leave)
            }
        }
    }
    /// Whether the owner already agreed to this, by trusting the conversation.
    fn trusts(&self, q: &Question) -> bool {
        q.trustable() && self.trusted.contains(&q.talk)
    }
    /// Let a conversation go ahead with ordinary actions until the app ends.
    pub(super) async fn trust(&mut self, k: &str) {
        let Some(q) = self.questions.get(k).filter(|q| q.trustable()) else {
            return;
        };
        self.trusted.insert(q.talk.clone());
        self.settle(k, Answer::Allow).await;
        let waiting: Vec<String> = self
            .questions
            .iter()
            .filter(|(_, q)| self.trusts(q))
            .map(|(k, _)| k.clone())
            .collect();
        for k in waiting {
            self.settle(&k, Answer::Allow).await
        }
    }
    /// Ask again each time: in one conversation, or in all if `id` is empty.
    pub(super) async fn distrust(&mut self, ai: Option<&str>, q: &Value, id: &str) -> Result<()> {
        if id.is_empty() {
            self.trusted.clear();
            return self.refresh(ai, q).await;
        }
        self.trusted.remove(id);
        self.acknowledge(q, "這個對話恢復每次詢問");
        let gone = self
            .api
            .call(
                "editMessageReplyMarkup",
                json!({"chat_id":self.b.owner,"message_id":q["message"]["message_id"]}),
            )
            .await;
        match gone {
            Err(e) if !rejected(&e) => Err(e),
            _ => Ok(()),
        }
    }
    pub(super) async fn show_question(&mut self, k: &str) -> Result<()> {
        let Some(q) = self.questions.get(k) else {
            return Ok(());
        };
        let (ai, mid, step) = (q.ai.clone(), q.mid, q.picked.len());
        let (text, code) = q.render(None);
        let desktop = matches!(q.source, Source::Desktop(_));
        let choice = q.request.choices.get(step).cloned();
        let (marked, blind, trustable) = (q.marked.clone(), q.blind, q.trustable());
        let mut rows = vec![];
        if let Some(c) = choice {
            for (n, (label, _)) in c.options.iter().enumerate() {
                let label = match (c.multi, marked.contains(&n)) {
                    (true, true) => format!("☑️ {label}"),
                    (true, false) => format!("⬜ {label}"),
                    _ => label.clone(),
                };
                rows.push(vec![self.button(
                    &ai,
                    &label,
                    Action::Pick(k.into(), step, n),
                )])
            }
            if !marked.is_empty() {
                rows.push(vec![self.button(
                    &ai,
                    "送出選擇",
                    Action::Next(k.into(), step),
                )])
            }
        } else {
            let mut row = vec![];
            if !blind {
                row.push(self.button(&ai, "允許一次", Action::Reply(k.into(), Answer::Allow)))
            }
            row.push(self.button(&ai, "拒絕", Action::Reply(k.into(), Answer::Deny)));
            rows.push(row);
            if trustable {
                rows.push(vec![self.button(
                    &ai,
                    "這個對話都允許",
                    Action::Trust(k.into()),
                )])
            }
        }
        if desktop {
            rows.push(vec![self.button(
                &ai,
                "在電腦上處理",
                Action::Reply(k.into(), Answer::Leave),
            )])
        }
        let mid = self
            .api
            .card(&self.b, &ai, &text, code, rows, (mid > 0).then_some(mid))
            .await?;
        if let Some(q) = self.questions.get_mut(k) {
            q.mid = mid
        }
        Ok(())
    }
    /// Record the answer to the current step, then show the next one or finish.
    pub(super) async fn answer(&mut self, k: &str, labels: Vec<String>) -> Result<()> {
        let Some(q) = self.questions.get_mut(k) else {
            return Ok(());
        };
        q.picked.push(labels);
        let marked = std::mem::take(&mut q.marked);
        if q.picked.len() < q.request.choices.len() {
            let shown = self.show_question(k).await;
            if let (Err(_), Some(q)) = (&shown, self.questions.get_mut(k)) {
                // The owner still sees this step, and will answer it again.
                q.picked.pop();
                q.marked = marked
            }
            return shown;
        }
        let picked = q.picked.clone();
        self.settle(k, Answer::Picked(picked)).await;
        Ok(())
    }
    /// Pass on the decision, and leave a record without buttons on the phone.
    pub(super) async fn settle(&mut self, k: &str, answer: Answer) {
        let Some(mut q) = self.questions.remove(k) else {
            return;
        };
        let trusted = answer == Answer::Allow && self.trusts(&q);
        let state = match &answer {
            Answer::Allow if trusted => "✅ 已允許，這個對話之後自動允許",
            Answer::Allow => "✅ 已允許一次",
            Answer::Deny => "🚫 已拒絕",
            Answer::Leave => "💻 留在電腦上處理",
            Answer::Picked(_) => "✅ 已回答",
        };
        let stopped = matches!(q.source, Source::Job(id)
            if self.running.get(&id).is_none_or(|j| j.cancel.is_cancelled()));
        let answer = if stopped { Answer::Deny } else { answer };
        q.reply.send(&q.request, answer);
        self.mark(
            &q,
            if stopped {
                "🚫 任務已停止"
            } else {
                state
            },
            if trusted && !stopped {
                let data = format!("{DISTRUST}{}", q.talk);
                vec![vec![json!({"text":"恢復每次詢問","callback_data":data})]]
            } else {
                vec![]
            },
        )
        .await
    }
    pub(super) async fn mark(&self, q: &Question, state: &str, rows: Vec<Vec<Value>>) {
        let (text, code) = q.render(Some(state));
        let _ = self
            .api
            .card(&self.b, &q.ai, &text, code, rows, Some(q.mid))
            .await;
    }
    /// Close requests that ran out of time or were settled on the computer.
    pub(super) async fn sweep(&mut self) {
        for q in self.questions.values_mut() {
            if let Some(accepted) = q.record.as_mut().and_then(ask::Record::outcome) {
                q.over = true;
                q.answered = accepted && !q.request.choices.is_empty()
            }
        }
        let now = Instant::now();
        let over: Vec<String> = self
            .questions
            .iter()
            .filter(|(_, q)| q.over || q.expires <= now || q.reply.closed())
            .map(|(k, _)| k.clone())
            .collect();
        for k in over {
            let Some(mut q) = self.questions.remove(&k) else {
                continue;
            };
            let state = match (&q.source, q.over || q.reply.closed()) {
                (Source::Desktop(_), true) if q.answered => "✅ 已在電腦上回答",
                (Source::Desktop(_), true) => "💻 電腦上已處理",
                (Source::Desktop(_), false) => "⌛ 已逾時，留在電腦上處理",
                (_, true) => "💻 已在別處處理",
                (_, false) => "⌛ 已逾時，已拒絕",
            };
            let answer = if matches!(q.source, Source::Job(_)) {
                Answer::Deny
            } else {
                Answer::Leave
            };
            q.reply.send(&q.request, answer);
            self.mark(&q, state, vec![]).await
        }
    }
    /// Requests from programs on the computer.
    pub(super) async fn take_asks(&mut self) {
        for p in ask::collect(&self.asks) {
            let (mut s, mut reply) = (p.session, p.reply);
            let native = s.native.clone().unwrap_or_default();
            let remote = self.remote.contains(&native);
            // Codex asks on screen only after this decision. Someone sitting at the
            // computer should not have to wait for the phone first.
            let present = s.ai == "codex" && !remote && (self.idle)() < 60.0;
            let trusted = self.trusted.contains(&native) && p.request.routine(&s.cwd);
            if !self.b.agents.enabled(&s.ai) || (present && !trusted) || p.reviewed {
                reply.send(&p.request, Answer::Leave);
                continue;
            }
            let limit = if s.ai == "codex" && !remote {
                SHORT
            } else {
                LIMIT
            };
            // Named after the project, but judged by the folder it really runs in.
            let at = s.cwd.clone();
            s.cwd = self.project(&s).unwrap_or(s.cwd);
            let from = (s.ai.clone(), s.asker(), at);
            let source = Source::Desktop(native);
            let mut q = Question::new(source, from, p.request, reply, limit);
            q.record = p.record;
            self.put(q).await
        }
    }
}
