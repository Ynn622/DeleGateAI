//! Starting, listing and continuing conversations, also in step with the desktop apps.
use super::*;

/// Only for the person who uses this computer.
pub(super) fn private_dir(dir: &Path) -> std::io::Result<()> {
    let mut make = std::fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut make, 0o700);
    make.recursive(true).create(dir)
}
/// The first of `name`, `name-2`, `name-3` and so on that will do.
pub(super) fn numbered(base: &Path, name: &str, fits: impl Fn(&Path) -> bool) -> Option<PathBuf> {
    (1..100)
        .map(|n| match n {
            1 => base.join(name),
            _ => base.join(format!("{name}-{n}")),
        })
        .find(|dir| fits(dir))
}
pub(super) fn ago(seconds: i64) -> String {
    match seconds.max(0) / 60 {
        0 => "剛剛".into(),
        m if m < 60 => format!("{m} 分鐘前"),
        m if m < 1440 => format!("{} 小時前", m / 60),
        m => format!("{} 天前", m / 1440),
    }
}
impl Hub {
    /// A new folder like those of the Claude app, which also goes by the name when it cleans
    /// up: it removes folders no conversation there uses, empty ones after an hour and
    /// others after a week without changes.
    pub(super) fn scratch(&self) -> Option<PathBuf> {
        let sql = "SELECT 'scratch-'||strftime('%Y-%m-%d','now')||'-'||lower(hex(randomblob(3)))";
        let name: String = self.db.0.query_row(sql, [], |r| r.get(0)).ok()?;
        Some(self.claude.scratch()?.join(name))
    }
    /// A new folder like those of the Codex app: `<date>/<name>` with only a-z, 0-9 and -.
    pub(super) fn dated(&self) -> Option<PathBuf> {
        if !self.codex.is_dir() {
            return None;
        }
        let sql = "SELECT strftime('%Y-%m-%d/telegram-%H%M','now','localtime')";
        let name: String = self.db.0.query_row(sql, [], |r| r.get(0)).ok()?;
        numbered(&self.codex, &name, |dir| !dir.exists())
    }
    /// Start a conversation without a project. The assistants need some folder to work in.
    /// The home folder would open everything in it to them, and sharing one folder would
    /// mix up the files of different conversations.
    pub(super) async fn chat(&mut self, ai: &str) -> Result<()> {
        // Both desktop apps go by the path to tell that a conversation has no project.
        let shared = match ai {
            "claude" => self.scratch(),
            "codex" => self.dated(),
            _ => None,
        };
        // macOS may ask the person first, who is not at the computer, so do not wait for it.
        let shared = match shared {
            Some(dir) => {
                let made = tokio::task::spawn_blocking(move || {
                    (!dir.exists() && private_dir(&dir).is_ok()).then_some(dir)
                });
                tokio::time::timeout(Duration::from_secs(3), made)
                    .await
                    .ok()
                    .and_then(|r| r.ok().flatten())
            }
            None => None,
        };
        let cwd = if shared.is_some() {
            shared
        } else {
            let name: String = self.db.0.query_row(
                "SELECT 'chat-'||strftime('%m%d-%H%M','now','localtime')",
                [],
                |r| r.get(0),
            )?;
            std::fs::create_dir_all(&self.chats)?;
            numbered(&self.chats, &name, |dir| std::fs::create_dir(dir).is_ok())
        };
        let Some(cwd) = cwd else {
            return self
                .say(ai, "無法建立對話資料夾，請檢查磁碟空間與權限。")
                .await;
        };
        let s = Session::new(ai, cwd, None, "新對話".into(), now() * 1000);
        let s = self.db.select(&s)?;
        self.db.set(&format!("chat{}", s.id), "1")?;
        let text = format!(
            "✨ 新對話 · {}\n直接輸入訊息就能開始。\n\n要在電腦的專案裡工作，請改用 /projects。",
            s.place()
        );
        match self.api.send(&self.b, ai, &text, vec![]).await {
            Ok(mid) => self.db.map(&s, mid, true),
            Err(e) => {
                // Nobody knows of it, so it would only fill the history.
                self.db.remove(&s)?;
                let _ = std::fs::remove_dir(&s.cwd);
                Err(e)
            }
        }
    }
    pub(super) async fn menu(&mut self, ai: &str, history: bool) -> Result<()> {
        let mut entries = vec![];
        if history {
            let notes = if ai == "claude" {
                self.claude.notes()
            } else {
                HashMap::new()
            };
            entries = self.db.recent(ai)?;
            // Deleted or archived on the computer since.
            entries.retain(|s| {
                s.native
                    .as_ref()
                    .is_none_or(|id| notes.get(id) != Some(&true) && self.kept(ai, id))
            });
            let mut found = agents::history(ai, notes.clone()).await;
            for list in [&mut entries, &mut found] {
                list.retain(|s| s.native.as_ref().is_none_or(|id| !self.removed(id, &notes)))
            }
            // A conversation may have got its name, or another one, since we noted it.
            for s in &mut entries {
                if let Some(f) = found.iter().find(|f| f.native == s.native) {
                    s.title = f.title.clone()
                }
            }
            entries.extend(found);
            entries.sort_by_key(|s| std::cmp::Reverse(s.touched));
            let mut seen = HashSet::new();
            entries.retain(|s| seen.insert(s.native.clone().unwrap_or_else(|| s.id.clone())));
        } else {
            for f in std::fs::read_dir(&self.root)?.flatten() {
                if f.file_type()?.is_dir() && !f.file_name().to_string_lossy().starts_with('.') {
                    entries.push(Session::new(
                        ai,
                        f.path(),
                        None,
                        "新對話".into(),
                        now() * 1000,
                    ))
                }
            }
            entries.sort_by_key(|s| s.project())
        }
        if entries.is_empty() {
            return self
                .say(
                    ai,
                    if history {
                        "沒有可接續的對話，請用 /new。"
                    } else {
                        "~/Projects 裡沒有專案資料夾。不需要專案時請用 /new。"
                    },
                )
                .await;
        }
        self.page(ai, Arc::new(entries), 0, history, None).await
    }
    pub(super) async fn page(
        &mut self,
        ai: &str,
        entries: Arc<Vec<Session>>,
        page: usize,
        history: bool,
        edit: Option<i64>,
    ) -> Result<()> {
        let pages = entries.len().div_ceil(8);
        let heading = if history {
            "🕘 選擇要接續的對話"
        } else {
            "📁 選擇專案，建立新對話"
        };
        let mut lines = vec![(true, heading.to_string())];
        let mut rows = vec![];
        if history {
            // Names are too long for buttons, so the list is in the text.
            let current = self.db.resolve(ai, None)?.and_then(|s| s.native);
            let mut row = vec![];
            for (n, s) in entries.iter().enumerate().skip(page * 8).take(8) {
                let title: String = s.title.chars().take(60).collect();
                lines.push((true, format!("\n{}. {title}", n + 1)));
                let mut about = format!("📁 {} · {}", s.folder(), ago(now() - s.touched / 1000));
                if current.is_some() && s.native == current {
                    about += " · 目前對話"
                }
                lines.push((false, about));
                row.push(self.button(ai, &(n + 1).to_string(), Action::Choose(s.clone())))
            }
            rows.extend(row.chunks(4).map(<[Value]>::to_vec));
            lines.push((
                false,
                "\n按號碼選擇。請先確認電腦上的任務已結束。".to_string(),
            ))
        } else {
            for s in entries.iter().skip(page * 8).take(8) {
                rows.push(vec![self.button(
                    ai,
                    &s.project(),
                    Action::Choose(s.clone()),
                )])
            }
        }
        let mut nav = vec![];
        if page > 0 {
            nav.push(self.button(
                ai,
                "上一頁",
                Action::Page(entries.clone(), page - 1, history),
            ))
        }
        nav.push(json!({"text":"關閉","callback_data":CLOSE}));
        if (page + 1) * 8 < entries.len() {
            nav.push(self.button(ai, "下一頁", Action::Page(entries, page + 1, history)))
        }
        rows.push(nav);
        if pages > 1 {
            lines.push((false, format!("第 {}/{pages} 頁", page + 1)))
        }
        if let Some(mid) = edit {
            let edited = self
                .api
                .list(&self.b, None, &lines, rows.clone(), Some(mid))
                .await;
            match edited {
                // Only a refused edit (deleted or too old) needs a new menu.
                Err(e) if rejected(&e) => {}
                done => return done,
            }
        }
        self.api
            .list(&self.b, Some(self.b.topic(ai)), &lines, rows, None)
            .await
    }
    pub(super) fn kept(&self, ai: &str, native: &str) -> bool {
        let home = if ai == "claude" {
            &self.homes.0
        } else {
            &self.homes.1
        };
        agents::kept(ai, home, native)
    }
    /// Whether /new made it. Its folder may have been removed while it was empty.
    pub(super) fn from_new(&self, s: &Session) -> bool {
        s.cwd.starts_with(&self.chats) || !self.db.meta(&format!("chat{}", s.id)).is_empty()
    }
    /// Imported into the desktop app by us, and deleted there since.
    pub(super) fn removed(&self, native: &str, notes: &HashMap<String, bool>) -> bool {
        !notes.is_empty()
            && !notes.contains_key(native)
            && self.db.meta(&format!("import{native}")) == "done"
    }
    /// Show conversations from /new in the Claude desktop app, once each and one at a time.
    pub(crate) async fn import(&mut self) -> Result<()> {
        let waiting = self.db.imports()?;
        if waiting.is_empty() {
            return Ok(());
        }
        let notes = self.claude.notes();
        for (native, tries) in waiting {
            let key = format!("import{native}");
            if notes.contains_key(&native) {
                self.db.set(&key, "done")?;
                continue;
            }
            let working = |s: &Session| s.native.as_deref() == Some(&native);
            if self.running.values().any(|j| working(&j.s)) {
                continue;
            }
            let cwd: String = self.db.0.query_row(
                "SELECT cwd FROM sessions WHERE ai='claude' AND native=?",
                [&native],
                |r| r.get(0),
            )?;
            private_dir(Path::new(&cwd))?;
            let (desktop, id) = (self.claude.clone(), native.clone());
            let opened =
                tokio::task::spawn_blocking(move || (desktop.quiet)() && (desktop.open)(&id)).await;
            // Not counted while the app is closed or in use.
            if opened.unwrap_or(false) {
                let next = if tries < 2 {
                    (tries + 1).to_string()
                } else {
                    "skip".into()
                };
                self.db.set(&key, &next)?;
            }
            break;
        }
        Ok(())
    }
}
