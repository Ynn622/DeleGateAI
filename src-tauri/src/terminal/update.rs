//! Newer versions, for those who installed with `scripts/get.sh`.
use super::*;
use crate::release::{newer, newest, VERSION};
use std::sync::{Arc, OnceLock};

/// The one this version came with, so that nothing but the release is downloaded.
const SCRIPT: &str = include_str!("../../../scripts/get.sh");

/// Where the script puts the program, if this is that one.
fn installed() -> Option<PathBuf> {
    let path = dirs::home_dir()?.join(".local/bin/delegateai");
    let same = path.canonicalize().ok()? == std::env::current_exe().ok()?.canonicalize().ok()?;
    same.then_some(path)
}
/// Asks once in the background, so that the menu does not wait for it.
pub struct News(Option<Arc<OnceLock<String>>>);
impl News {
    pub fn ask() -> Self {
        Self(installed().map(|_| {
            let found = Arc::new(OnceLock::new());
            let to = found.clone();
            std::thread::spawn(move || newest().map(|version| to.set(version)));
            found
        }))
    }
    /// Whether this version can be replaced here.
    pub fn possible(&self) -> bool {
        self.0.is_some()
    }
    /// Empty until it is known.
    pub fn text(&self) -> String {
        match self.0.as_ref().and_then(|found| found.get()) {
            Some(version) if newer(version) => format!("有新版 {version}"),
            Some(_) => "已是最新".into(),
            None => String::new(),
        }
    }
}
/// The new program, if there was one.
pub fn run(lock: &File) -> Result<Option<PathBuf>> {
    let path = installed().context("這個版本不是用安裝指令裝的，請用原本的方式更新")?;
    // Another source, such as a version that is being tested, is always taken.
    if std::env::var_os("DELEGATEAI_FROM").is_none() {
        let version = newest().context("查不到最新版本，請檢查網路後再試")?;
        if !newer(&version) {
            tell(&format!("✓ 已是最新版 {VERSION}"));
            return Ok(None);
        }
    }
    let done = Command::new("sh")
        .args(["-c", SCRIPT])
        .env("DELEGATEAI_UPDATE", "1")
        .status()?;
    ensure!(done.success(), "更新沒有完成");
    if is_running(lock) && !systemd::running() {
        tell("! 正在執行的還是舊版，請把它結束後重新執行");
    }
    Ok(Some(path))
}
