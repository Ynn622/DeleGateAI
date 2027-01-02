use anyhow::{anyhow, bail, ensure, Result};
use regex::Regex;
use reqwest::{redirect::Policy, Client};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    sync::LazyLock,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

/// Where the bold part of a line ends.
pub const PLAIN: char = '\u{3}';
pub fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}
pub fn secret(s: &str) -> bool {
    static FORMAT: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^[0-9]+:[a-zA-Z0-9_-]{20,}$").unwrap());
    FORMAT.is_match(s)
}
static SECRETS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b\d{5,}:[\w-]{20,}|\b(?:sk-|ghp_|github_pat_)[\w-]{15,}|(?:Bearer\s+|(?:password|token|secret|api_key)\s*[=:]\s*)\S+").unwrap()
});
pub fn redact(s: &str) -> String {
    SECRETS.replace_all(s, "[已遮蔽]").to_string()
}
/// What `redact` would take out.
pub fn secrets(s: &str) -> Vec<&str> {
    SECRETS.find_iter(s).map(|m| m.as_str()).collect()
}
pub fn parts(text: &str) -> Vec<String> {
    let mut out = vec![];
    let mut buf = String::new();
    let mut len = 0;
    for c in redact(text).chars() {
        if len + c.len_utf16() > 3500 {
            out.push(std::mem::take(&mut buf));
            len = 0
        }
        len += c.len_utf16();
        buf.push(c)
    }
    if !buf.is_empty() || out.is_empty() {
        out.push(buf)
    }
    out
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Agents {
    pub codex: bool,
    pub claude: bool,
}
impl Default for Agents {
    fn default() -> Self {
        Self {
            codex: true,
            claude: true,
        }
    }
}
impl Agents {
    pub fn valid(self) -> bool {
        self.codex || self.claude
    }
    pub fn enabled(self, ai: &str) -> bool {
        match ai {
            "codex" => self.codex,
            "claude" => self.claude,
            _ => false,
        }
    }
    pub fn names(self) -> &'static str {
        match (self.codex, self.claude) {
            (true, true) => "Codex、Claude",
            (true, false) => "Codex",
            (false, true) => "Claude",
            _ => "無",
        }
    }
}
#[derive(Default, Clone, Serialize, Deserialize)]
pub struct Binding {
    pub agents: Agents,
    pub owner: i64,
    pub offset: i64,
    pub codex: i64,
    pub claude: i64,
}
impl Binding {
    pub fn topic(&self, ai: &str) -> i64 {
        if ai == "codex" {
            self.codex
        } else {
            self.claude
        }
    }
    pub fn identify<'a>(&self, u: &'a Value) -> Option<(&'static str, &'a Value, bool)> {
        let cb = u["callback_query"].is_object();
        let action = if cb {
            &u["callback_query"]
        } else {
            &u["message"]
        };
        let m = if cb { &action["message"] } else { action };
        if self.owner <= 0
            || m["chat"]["type"] != "private"
            || m["chat"]["id"] != self.owner
            || action["from"]["id"] != self.owner
        {
            return None;
        }
        let t = m["message_thread_id"].as_i64()?;
        if t <= 0 {
            return None;
        }
        let ai = if t == self.codex {
            "codex"
        } else if t == self.claude {
            "claude"
        } else {
            return None;
        };
        self.agents.enabled(ai).then_some((ai, m, cb))
    }
}
/// Telegram answered, but refused the call. `Display` stays short so that no
/// server text reaches the interface.
#[derive(Debug)]
pub struct Refused {
    pub code: i64,
    pub retry_after: u64,
}
impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "Telegram {}", self.code)
    }
}
impl std::error::Error for Refused {}
/// Telegram could not be reached. Says nothing else, as details may hold the token.
#[derive(Debug)]
pub struct Offline;
impl std::fmt::Display for Offline {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("network")
    }
}
impl std::error::Error for Offline {}
/// A problem in words meant for the user. Any other error stays out of the interface.
#[derive(Debug)]
pub struct Told(pub &'static str);
impl std::fmt::Display for Told {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(self.0)
    }
}
impl std::error::Error for Told {}
/// Show a message as a reply, or as an ordinary one if the other was deleted.
fn quote(v: &mut Value, reply: Option<i64>) {
    if let Some(mid) = reply {
        v["reply_parameters"] = json!({"message_id":mid,"allow_sending_without_reply":true})
    }
}
pub fn refusal(e: &anyhow::Error) -> Option<&Refused> {
    e.downcast_ref()
}
/// Whether Telegram will not do this, however often it is tried. For an edit that means
/// the message was deleted, is too old, or would not change.
pub fn rejected(e: &anyhow::Error) -> bool {
    refusal(e).is_some_and(|r| r.code == 400)
}
fn message_id(m: &Value) -> Result<i64> {
    m["message_id"]
        .as_i64()
        .ok_or_else(|| anyhow!("missing message id"))
}
#[derive(Clone)]
pub struct Api {
    #[cfg(test)]
    mock: Option<std::sync::Arc<dyn Fn(&str, Value) -> Result<Value> + Send + Sync>>,
    client: Client,
    base: String,
    /// Holds the time until which messages make no sound. Empty means off.
    pub quiet: std::path::PathBuf,
}
/// Until when messages make no sound, unless that is over.
pub fn quiet(file: &std::path::Path) -> Option<i64> {
    let until = std::fs::read_to_string(file).ok()?.trim().parse().ok()?;
    (until > now()).then_some(until)
}
impl Api {
    pub fn quiet(&self) -> Option<i64> {
        quiet(&self.quiet)
    }
    pub fn new(token: &str) -> Result<Self> {
        ensure!(secret(token), Told("Token 格式不符"));
        Ok(Self {
            #[cfg(test)]
            mock: None,
            client: Client::builder()
                .redirect(Policy::none())
                .connect_timeout(Duration::from_secs(12))
                // One HTTP/2 connection carries everything. The waiting request keeps it
                // open, so a card needs no new connection. The pings notice a dead one,
                // for example after sleep, before a request runs into its time limit.
                .http2_keep_alive_interval(Duration::from_secs(15))
                .http2_keep_alive_timeout(Duration::from_secs(8))
                .build()?,
            // Only a build made for tests can name another server.
            base: format!(
                "{}/bot{token}",
                option_env!("HUB_TEST_API").unwrap_or("https://api.telegram.org")
            ),
            quiet: Default::default(),
        })
    }
    pub async fn call(&self, method: &str, mut v: Value) -> Result<Value> {
        if method.starts_with("send") && self.quiet().is_some() {
            v["disable_notification"] = json!(true)
        }
        #[cfg(test)]
        if let Some(f) = &self.mock {
            let r = f(method, v);
            if r.as_ref().is_err_and(|e| e.to_string() == "hang") {
                std::future::pending::<()>().await
            }
            return r;
        }
        let r = self
            .client
            .post(format!("{}/{method}", self.base))
            .timeout(Duration::from_secs(if method == "getUpdates" {
                40
            } else {
                15
            }))
            .json(&v)
            .send()
            .await
            .map_err(|_| Offline)?;
        Self::result(r).await
    }
    async fn result(r: reqwest::Response) -> Result<Value> {
        let data: Value = r.json().await.map_err(|_| Offline)?;
        if data["ok"] != true {
            let code = data["error_code"].as_i64().unwrap_or_default();
            let retry_after = data["parameters"]["retry_after"].as_u64().unwrap_or(2);
            if code == 429 {
                tokio::time::sleep(Duration::from_secs(retry_after.min(60))).await;
            }
            bail!(Refused { code, retry_after })
        }
        Ok(data["result"].clone())
    }
    pub async fn download(&self, file: &str) -> Result<Vec<u8>> {
        let info = self.call("getFile", json!({"file_id":file})).await?;
        let path = info["file_path"].as_str().unwrap_or_default();
        #[cfg(test)]
        if self.mock.is_some() {
            return Ok(std::fs::read(path)?);
        }
        ensure!(
            !path.is_empty() && !path.contains("..") && !path.contains(['?', '#']),
            "file"
        );
        let url = format!("{}/{path}", self.base.replacen("/bot", "/file/bot", 1));
        let read = async {
            let mut r = self.client.get(url).send().await?.error_for_status()?;
            let mut data = vec![];
            while let Some(part) = r.chunk().await? {
                data.extend_from_slice(&part);
                if data.len() as u64 > crate::images::LARGEST {
                    break;
                }
            }
            Ok::<_, reqwest::Error>(data)
        };
        // The error would include the address, and with it the token.
        tokio::time::timeout(Duration::from_secs(30), read)
            .await
            .ok()
            .and_then(|r| r.ok())
            .ok_or_else(|| Offline.into())
    }
    /// Send a picture, without a sound since it follows its answer. One that Telegram will not show as a photo goes as a file.
    pub async fn picture(
        &self,
        chat: i64,
        thread: Option<i64>,
        file: &std::path::Path,
    ) -> Result<Vec<i64>> {
        let data = std::fs::read(file)?;
        let name = file.file_name().unwrap_or_default().to_string_lossy();
        let name = redact(&name).replace(['"', '\r', '\n', '\\'], "_");
        let caption = redact(&crate::images::caption(file));
        let photo = data.len() <= 10_000_000 && !name.to_lowercase().ends_with(".gif");
        if photo {
            match self
                .upload(
                    "sendPhoto",
                    "photo",
                    chat,
                    thread,
                    (&name, &caption),
                    &data,
                    true,
                )
                .await
            {
                Err(e) if rejected(&e) => {}
                done => return done,
            }
        }
        self.upload(
            "sendDocument",
            "document",
            chat,
            thread,
            (&name, &caption),
            &data,
            true,
        )
        .await
    }
    /// Text that is too long for a message.
    pub async fn document(&self, b: &Binding, ai: &str, caption: &str, text: &str) -> Result<()> {
        self.upload(
            "sendDocument",
            "document",
            b.owner,
            Some(b.topic(ai)),
            ("request.txt", caption),
            redact(text).as_bytes(),
            false,
        )
        .await?;
        Ok(())
    }
    #[allow(clippy::too_many_arguments)]
    async fn upload(
        &self,
        method: &str,
        field: &str,
        chat: i64,
        thread: Option<i64>,
        (name, caption): (&str, &str),
        data: &[u8],
        silent: bool,
    ) -> Result<Vec<i64>> {
        let mut fields = vec![
            ("chat_id", chat.to_string()),
            ("caption", caption.to_string()),
        ];
        if let Some(thread) = thread {
            fields.push(("message_thread_id", thread.to_string()))
        }
        if silent || self.quiet().is_some() {
            fields.push(("disable_notification", "true".into()))
        }
        #[cfg(test)]
        if self.mock.is_some() {
            let fields: serde_json::Map<String, Value> = fields
                .into_iter()
                .map(|(k, v)| (k.into(), json!(v)))
                .collect();
            let m = self
                .call(method, json!({"fields":fields,"size":data.len()}))
                .await?;
            return Ok(m["message_id"].as_i64().into_iter().collect());
        }
        let line = format!("hub{}", uuid::Uuid::new_v4().simple());
        let mut body = vec![];
        for (key, value) in fields {
            body.extend(
                format!(
                    "--{line}\r\nContent-Disposition: form-data; name=\"{key}\"\r\n\r\n{value}\r\n"
                )
                .bytes(),
            )
        }
        body.extend(format!("--{line}\r\nContent-Disposition: form-data; name=\"{field}\"; filename=\"{name}\"\r\nContent-Type: application/octet-stream\r\n\r\n").bytes());
        body.extend(data);
        body.extend(format!("\r\n--{line}--\r\n").bytes());
        let r = self
            .client
            .post(format!("{}/{method}", self.base))
            .timeout(Duration::from_secs(60))
            .header(
                "Content-Type",
                format!("multipart/form-data; boundary={line}"),
            )
            .body(body)
            .send()
            .await
            .map_err(|_| Offline)?;
        let m = Self::result(r).await?;
        Ok(m["message_id"].as_i64().into_iter().collect())
    }
    pub async fn check(&self) -> Result<Value> {
        let bot = self.call("getMe", json!({})).await?;
        ensure!(
            bot["is_bot"] == true && bot["id"].is_i64() && bot["username"].is_string(),
            Told("Bot 身分無效")
        );
        ensure!(
            bot["has_topics_enabled"] == true,
            Told("請到 BotFather 啟用私聊話題後重試")
        );
        let wh = self.call("getWebhookInfo", json!({})).await?;
        ensure!(
            wh["url"] == "",
            Told("此 Bot 已使用 Webhook，請建立專用 Bot")
        );
        Ok(bot)
    }
    pub async fn updates(&self, offset: i64) -> Result<Vec<Value>> {
        let v=self.call("getUpdates",json!({"offset":offset,"timeout":20,"allowed_updates":["message","callback_query"]})).await?;
        Ok(serde_json::from_value(v)?)
    }
    pub async fn notice(&self, chat: i64, text: &str) {
        // A pairing status goes to the private chat before topic IDs exist.
        let _ = tokio::time::timeout(
            Duration::from_secs(5),
            self.call("sendMessage", json!({"chat_id":chat,"text":text})),
        )
        .await;
    }
    pub async fn send(
        &self,
        b: &Binding,
        ai: &str,
        text: &str,
        buttons: Vec<Vec<Value>>,
    ) -> Result<i64> {
        let mut v = json!({"chat_id":b.owner,"message_thread_id":b.topic(ai),"text":redact(text),"link_preview_options":{"is_disabled":true}});
        if !buttons.is_empty() {
            v["reply_markup"] = json!({"inline_keyboard":buttons})
        }
        message_id(&self.call("sendMessage", v).await?)
    }
    /// Tell the owner that a message arrived, below that message and without a sound.
    pub async fn offer(
        &self,
        owner: i64,
        topic: Option<i64>,
        text: &str,
        reply: Option<i64>,
        row: Value,
    ) -> Result<i64> {
        let mut v = json!({"chat_id":owner,"text":text,"reply_markup":{"inline_keyboard":[row]}});
        if let Some(topic) = topic {
            v["message_thread_id"] = json!(topic)
        }
        quote(&mut v, reply);
        message_id(&self.call("sendMessage", v).await?)
    }
    pub async fn receipt(
        &self,
        b: &Binding,
        ai: &str,
        text: &str,
        reply: i64,
        buttons: Vec<Vec<Value>>,
    ) -> Result<i64> {
        let mut v = json!({"chat_id":b.owner,"message_thread_id":b.topic(ai),"text":text,"disable_notification":true});
        quote(&mut v, Some(reply));
        if !buttons.is_empty() {
            v["reply_markup"] = json!({"inline_keyboard":buttons})
        }
        message_id(&self.call("sendMessage", v).await?)
    }
    /// A message made of lines, new or in place of an earlier one. True marks a line in
    /// bold, up to `PLAIN` if it holds that.
    pub async fn list(
        &self,
        b: &Binding,
        thread: Option<i64>,
        lines: &[(bool, String)],
        buttons: Vec<Vec<Value>>,
        edit: Option<i64>,
    ) -> Result<()> {
        let mut text = String::new();
        let mut bold = vec![];
        for (heading, line) in lines {
            let line = redact(line);
            let shown = line.trim_start_matches('\n');
            text += &line[..line.len() - shown.len()];
            let (strong, rest) = shown.split_once(PLAIN).unwrap_or((shown, ""));
            if *heading {
                bold.push(json!({"type":"bold","offset":text.encode_utf16().count(),"length":strong.encode_utf16().count()}))
            }
            text += strong;
            text += rest;
            text.push('\n')
        }
        let mut v = json!({"chat_id":b.owner,"text":text.trim_end(),"entities":bold,"link_preview_options":{"is_disabled":true}});
        if !buttons.is_empty() {
            v["reply_markup"] = json!({"inline_keyboard":buttons})
        }
        let method = if let Some(mid) = edit {
            v["message_id"] = json!(mid);
            "editMessageText"
        } else {
            if let Some(thread) = thread {
                v["message_thread_id"] = json!(thread)
            }
            "sendMessage"
        };
        self.call(method, v).await?;
        Ok(())
    }
    /// Reply in whichever thread the owner wrote, including unknown ones.
    pub async fn hint(
        &self,
        chat: i64,
        thread: Option<i64>,
        text: &str,
        reply: Option<i64>,
    ) -> Result<i64> {
        let mut v =
            json!({"chat_id":chat,"text":redact(text),"link_preview_options":{"is_disabled":true}});
        quote(&mut v, reply);
        if let Some(thread) = thread {
            v["message_thread_id"] = json!(thread)
        }
        message_id(&self.call("sendMessage", v).await?)
    }
    /// Deliver an answer with formatting. If Telegram refuses the formatting, send
    /// the same text plainly. Returns every message ID, since each can be replied to.
    pub async fn deliver(
        &self,
        chat: i64,
        thread: Option<i64>,
        text: &str,
        reply: Option<i64>,
    ) -> Result<Vec<i64>> {
        let text = redact(text);
        let mut v =
            json!({"chat_id":chat,"rich_message":{"markdown":crate::rich::markdown(&text)}});
        quote(&mut v, reply);
        if let Some(thread) = thread {
            v["message_thread_id"] = json!(thread)
        }
        match self.call("sendRichMessage", v).await {
            Ok(m) => return Ok(vec![message_id(&m)?]),
            Err(e) if refusal(&e).is_some_and(|r| matches!(r.code, 400 | 404)) => {}
            Err(e) => return Err(e),
        }
        let mut ids = vec![];
        for part in parts(&crate::rich::plain(&text)) {
            let reply = reply.filter(|_| ids.is_empty());
            ids.push(self.hint(chat, thread, &part, reply).await?)
        }
        Ok(ids)
    }
    /// A request for the owner. `code` marks the UTF-16 range shown as a code block, which
    /// keeps the text exact. The caller has checked that nothing needs redaction.
    pub async fn card(
        &self,
        b: &Binding,
        ai: &str,
        text: &str,
        code: (usize, usize),
        buttons: Vec<Vec<Value>>,
        edit: Option<i64>,
    ) -> Result<i64> {
        let mut v = json!({"chat_id":b.owner,"text":text,"link_preview_options":{"is_disabled":true},"reply_markup":{"inline_keyboard":buttons}});
        if code.1 > 0 {
            v["entities"] = json!([{"type":"pre","offset":code.0,"length":code.1}])
        }
        let method = if let Some(mid) = edit {
            v["message_id"] = json!(mid);
            "editMessageText"
        } else {
            v["message_thread_id"] = json!(b.topic(ai));
            "sendMessage"
        };
        message_id(&self.call(method, v).await?)
    }
    pub async fn edit(
        &self,
        b: &Binding,
        mid: i64,
        text: &str,
        buttons: Vec<Vec<Value>>,
    ) -> Result<()> {
        self.call(
            "editMessageText",
            json!({"chat_id":b.owner,"message_id":mid,"text":redact(text),"reply_markup":{"inline_keyboard":buttons}}),
        )
        .await?;
        Ok(())
    }
    #[cfg(test)]
    pub fn at(base: String) -> Self {
        Self {
            client: Client::new(),
            base,
            quiet: Default::default(),
            mock: None,
        }
    }
    #[cfg(test)]
    pub fn fake(f: impl Fn(&str, Value) -> Result<Value> + Send + Sync + 'static) -> Self {
        Self {
            client: Client::new(),
            base: String::new(),
            quiet: Default::default(),
            mock: Some(std::sync::Arc::new(f)),
        }
    }
}
