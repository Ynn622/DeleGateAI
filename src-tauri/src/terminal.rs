//! Setup and control without a window, for computers that are only reached by a terminal.
use crate::{
    ai, notify,
    service::{self, Ui, View, Worker},
    telegram::{secret, Agents},
};
use anyhow::{bail, ensure, Context, Result};
use fs2::FileExt;
use screen::{complain, interactive, paint, pick, tell, Picked, Raw, Row, ACCENT, BOLD, DIM};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File},
    io::{BufRead, Read, Write},
    path::PathBuf,
    process::{Command, Stdio},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

mod menu;
mod screen;
mod update;

const HELP: &str = "\
DeleGateAI：從 Telegram 使用這台電腦上的 Claude Code 與 Codex

  delegateai                    開啟選單，還沒設定時會先帶你設定
  delegateai setup              連接 Telegram，也用來更換 Bot 或 AI 助理
  delegateai status             查看連線狀態
  delegateai start              在背景執行，開機時自動啟動
  delegateai stop               停止，開機時也不再啟動
  delegateai logs               查看紀錄（加上 -f 會持續顯示）
  delegateai run                在前景執行，按 Ctrl+C 結束
  delegateai notify on|off      電腦跑完也通知 Telegram
  delegateai approvals on|off   電腦的授權也能在 Telegram 按
  delegateai quiet 1h|30m|off   這段時間的訊息照收但不響
  delegateai update             更新到最新版
  delegateai logout             刪除 Token 並停止
  delegateai version            顯示版本";
/// Trying again will not help, so systemd must not do that.
const SETUP_NEEDED: i32 = 78;
const UNIT: &str = "delegateai.service";

/// What the running program tells `delegateai status`.
#[derive(Default, Serialize, Deserialize, PartialEq)]
struct State {
    phase: String,
    status: String,
    bot: String,
    count: usize,
    agents: Agents,
}
impl From<&View> for State {
    fn from(v: &View) -> Self {
        Self {
            phase: v.phase.clone(),
            status: v.status.clone(),
            bot: v.bot.clone(),
            count: v.count,
            agents: v.agents,
        }
    }
}
impl State {
    fn file() -> PathBuf {
        service::home().join("status.json")
    }
    fn load() -> Self {
        fs::read(Self::file())
            .ok()
            .and_then(|d| serde_json::from_slice(&d).ok())
            .unwrap_or_default()
    }
    fn save(&self) -> Result<()> {
        let mut tmp = tempfile::NamedTempFile::new_in(service::home())?;
        serde_json::to_writer(tmp.as_file_mut(), self)?;
        tmp.persist(Self::file())?;
        Ok(())
    }
}

/// `lock` is held by the program that is connected.
pub fn run(lock: File) -> i32 {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let result = match args[..] {
        ["setup"] => setup(&lock, Change::All),
        ["run"] => return serve(&lock),
        ["status"] => {
            status(&lock);
            Ok(())
        }
        ["start"] => start(&lock),
        ["stop"] => stop(&lock),
        ["logs"] => logs(false, 100),
        ["logs", "-f"] => logs(true, 100),
        ["notify", on @ ("on" | "off")] => notices(on == "on"),
        ["approvals", on @ ("on" | "off")] => approvals(on == "on"),
        ["quiet", time] => match quiet_minutes(time) {
            Some(minutes) => quiet(minutes),
            None => {
                complain("請寫成 30m、1h 或 off，最長 24h");
                return 2;
            }
        },
        ["update"] => update::run(&lock).map(|_| ()),
        ["logout"] => logout(&lock),
        ["version" | "--version" | "-V"] => {
            println!("DeleGateAI {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        ["help" | "--help" | "-h"] => {
            println!("{HELP}");
            Ok(())
        }
        [] if interactive() => match first(&lock) {
            Ok(0) => Ok(()),
            Ok(code) => return code,
            Err(e) => Err(e),
        },
        [] => {
            println!("{HELP}");
            if matches!(service::token(), Ok(None)) {
                println!("\n還沒設定，請從 delegateai setup 開始。");
            }
            Ok(())
        }
        _ => {
            eprintln!("{HELP}");
            return 2;
        }
    };
    match result {
        Ok(()) => 0,
        Err(e) => {
            complain(&e.to_string());
            1
        }
    }
}
/// `delegateai` by itself: the setup once, and the menu from then on.
fn first(lock: &File) -> Result<i32> {
    if service::token()?.is_none() {
        tell("▎DeleGateAI 設定");
        setup(lock, Change::All)?;
        println!();
    }
    menu::run(lock)
}

// Questions

fn say(text: &str) {
    print!("{text}");
    let _ = std::io::stdout().flush();
}
fn answer() -> Result<String> {
    let mut line = String::new();
    ensure!(std::io::stdin().lock().read_line(&mut line)? > 0, "已取消");
    Ok(line.trim().to_string())
}
/// Returns the number of the chosen text.
fn choice(question: &str, texts: &[&str], at: usize) -> Result<usize> {
    let hint = "↑↓ 選擇　Enter 確定　Esc 取消";
    let picked = pick(&mut at.clone(), hint, || {
        let rows = texts.iter().enumerate().map(|(n, t)| (n, Row::new(*t)));
        (vec![question.into()], rows.collect())
    })?;
    let Picked::Row(n) = picked else {
        bail!("已取消")
    };
    println!("{question} {}", paint(ACCENT, texts[n]));
    Ok(n)
}
fn yes(question: &str, default: bool) -> Result<bool> {
    if interactive() {
        return Ok(choice(question, &["是", "否"], usize::from(!default))? == 0);
    }
    loop {
        say(&format!(
            "{question} [{}] ",
            if default { "Y/n" } else { "y/N" }
        ));
        match answer()?.to_lowercase().as_str() {
            "" => return Ok(default),
            "y" | "yes" => return Ok(true),
            "n" | "no" => return Ok(false),
            _ => println!("請輸入 y 或 n。"),
        }
    }
}
/// The text is shown while it is typed or pasted, and shortened once it is complete.
fn ask_secret(question: &str) -> Result<String> {
    say(question);
    if !interactive() {
        return answer();
    }
    let raw = Raw::new().context("這個終端機不能輸入，請換一個")?;
    let mut text = String::new();
    for byte in std::io::stdin().lock().bytes() {
        match byte? {
            b'\r' | b'\n' => break,
            3 | 4 => {
                drop(raw);
                println!();
                bail!("已取消")
            }
            8 | 127 => {
                if text.pop().is_some() {
                    say("\x08 \x08")
                }
            }
            21 => say(&"\x08 \x08".repeat(std::mem::take(&mut text).len())),
            c @ b' '..=b'~' => {
                text.push(c.into());
                say(&text[text.len() - 1..])
            }
            _ => {}
        }
    }
    drop(raw);
    let text = text.trim().to_string();
    if secret(&text) {
        // Back to where the question began, also when the window is narrow.
        let up = screen::rows(question, &text) - 1;
        let up = if up > 0 {
            format!("\x1b[{up}A")
        } else {
            String::new()
        };
        let short = text.split(':').next().unwrap_or_default();
        say(&format!(
            "{up}\r\x1b[J{question}{}",
            paint(DIM, &format!("{short}:••••"))
        ));
    }
    println!();
    Ok(text)
}

// Setup

fn on_path(name: &str) -> bool {
    std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
        .any(|dir| dir.join(name).is_file())
}
fn choose() -> Result<Agents> {
    let (claude, codex) = (on_path("claude"), on_path("codex"));
    let only = |ai: &str| Agents {
        claude: ai == "claude",
        codex: ai == "codex",
    };
    tell("\n▎AI 助理");
    match (claude, codex) {
        (false, false) => {
            bail!("找不到 claude 或 codex 指令。請先安裝並登入其中一個，再執行一次。")
        }
        (true, false) => {
            tell("✓ 使用 Claude Code（沒有找到 codex）");
            return Ok(only("claude"));
        }
        (false, true) => {
            tell("✓ 使用 Codex（沒有找到 claude）");
            return Ok(only("codex"));
        }
        _ => {}
    }
    if interactive() {
        let names = ["兩個都用", "Claude Code", "Codex"];
        return Ok(match choice("要使用哪一個？", &names, 0)? {
            0 => Agents::default(),
            1 => only("claude"),
            _ => only("codex"),
        });
    }
    loop {
        say("要使用哪一個？1) Claude Code　2) Codex　3) 兩個都用 [3] ");
        match answer()?.as_str() {
            "1" => return Ok(only("claude")),
            "2" => return Ok(only("codex")),
            "" | "3" => return Ok(Agents::default()),
            _ => println!("請輸入 1、2 或 3。"),
        }
    }
}
fn ask_token() -> Result<String> {
    tell("\n▎建立 Bot");
    tell("1. 開啟 https://t.me/BotFather");
    println!(
        "2. 傳送 {}，照指示建立新的 Bot，不要和其他服務共用。",
        paint(BOLD, "/newbot")
    );
    println!(
        "3. 按 {} → 選你的 Bot → {}\n   → {}，打開 {}。\n",
        paint(BOLD, "Open App"),
        paint(BOLD, "Bot Settings"),
        paint(BOLD, "Threads Settings"),
        paint(BOLD, "Threaded Mode")
    );
    loop {
        let token = ask_secret("貼上 Bot Token 後按 Enter：")?;
        if secret(&token) {
            return Ok(token);
        }
        tell("! 這不是完整的 Token，請只貼上 BotFather 給的那一串。");
    }
}
/// Follow the connection until it works, asking what has to be asked.
fn connect(token: String, replace: bool, agents: Agents) -> Result<View> {
    let ui = Ui::default();
    let worker = Worker::start(ui.clone(), token, replace, Some(agents));
    let (mut seen, mut verified) = (String::new(), false);
    println!("{}", paint(DIM, "正在驗證…"));
    let result = loop {
        let v = ui.get();
        if !v.bot.is_empty() && !verified {
            verified = true;
            tell(&format!("✓ 已驗證 @{}", v.bot));
        }
        // Other changes, such as the notices switch, must not ask the same again.
        let step = format!("{} {}{}", v.phase, v.code, v.challenge);
        if step == seen {
            std::thread::sleep(Duration::from_millis(100));
            continue;
        }
        seen = step;
        match v.phase.as_str() {
            "pair" => {
                tell("\n▎配對手機");
                let (link, qr) = (&v.link, screen::qr(&v.link));
                // The code comes last, since it nearly fills a small window.
                if qr.is_some() {
                    println!(
                        "用手機掃描下面的 QR code，打開 Telegram 後按「開始」，5 分鐘內有效。"
                    );
                    tell(&format!("不能掃描時，開啟 {link}"));
                } else {
                    tell(&format!("5 分鐘內，開啟 {link} 後按「開始」。"));
                }
                println!("或把這一行傳給 @{}：{}\n", v.bot, paint(ACCENT, &v.code));
                if let Some(qr) = qr {
                    println!("{qr}");
                }
            }
            "confirm" => {
                let ok = yes(
                    &format!(
                        "收到「{}」（ID {}）的配對請求，是你本人嗎？",
                        v.user, v.owner
                    ),
                    false,
                );
                ui.approve(&v.challenge, matches!(ok, Ok(true)));
                if let Err(e) = ok {
                    break Err(e);
                }
            }
            "ready" => break Ok(v),
            "error" => break Err(anyhow::anyhow!(v.status)),
            _ => {}
        }
    };
    worker.stop();
    result
}
fn link(mut token: String, replace: bool, agents: Agents) -> Result<()> {
    loop {
        match connect(token.clone(), replace, agents) {
            Ok(v) => {
                tell(&format!("✓ 已連上 @{}，可以使用 {}", v.bot, agents.names()));
                return Ok(());
            }
            Err(e) => {
                tell(&format!("✗ {e}"));
                ensure!(yes("要再試一次嗎？", true)?, "設定還沒完成");
                if replace && !yes("用同一個 Token 嗎？", true)? {
                    token = ask_token()?;
                }
            }
        }
    }
}
/// What to ask for. The rest stays as it is.
#[derive(Clone, Copy, PartialEq)]
enum Change {
    All,
    Agents,
    Bot,
}
fn setup(lock: &File, change: Change) -> Result<()> {
    let was_on = systemd::running();
    ensure!(
        was_on || !is_running(lock),
        "DeleGateAI 正在執行，請先結束它再設定"
    );
    let now = State::load();
    let agents = match change {
        // Only once it has run is it known which ones were chosen.
        Change::Bot if !now.bot.is_empty() => now.agents,
        _ => choose()?,
    };
    let old = service::token()?;
    let keep = match old {
        Some(_) if change != Change::All => change == Change::Agents,
        Some(_) => !yes("已經有 Bot Token，要換成新的嗎？", false)?,
        None => false,
    };
    let old = old.filter(|_| keep);
    let first = match &old {
        Some(token) => token.clone(),
        None => ask_token()?,
    };
    // Only now, so that leaving at a question changes nothing.
    if was_on {
        systemd::call(&["stop", UNIT])?;
    }
    lock.try_lock_exclusive()
        .ok()
        .context("DeleGateAI 正在執行，請先結束它再設定")?;
    let done = link(first, old.is_none(), agents);
    FileExt::unlock(lock)?;
    if done.is_err() && was_on {
        let _ = systemd::call(&["start", UNIT]);
    }
    done?;
    if agents.codex {
        tell("\n▎信任 Codex 的通知");
        println!("執行 codex，在「Hooks need review」選 Review hooks，");
        println!("確認內容有 telegram-ai-hub.sh 後信任。");
    }
    tell("\n▎背景執行");
    if !systemd::available() {
        tell("! 這台電腦不能使用 systemd 的使用者服務。請用 delegateai run 執行。");
        return Ok(());
    }
    if was_on || yes("要在背景執行，並在開機時自動啟動嗎？", true)? {
        return start(lock);
    }
    println!("需要時執行 delegateai，在選單裡啟動。");
    Ok(())
}

// Running

static QUIT: AtomicBool = AtomicBool::new(false);
extern "C" fn quit(_: libc::c_int) {
    QUIT.store(true, Ordering::Relaxed)
}
fn serve(lock: &File) -> i32 {
    // A variable serves containers. The assistants must not get it.
    let given = std::env::var("DELEGATEAI_TOKEN").ok();
    std::env::remove_var("DELEGATEAI_TOKEN");
    let token = match given.map_or_else(service::token, |t| Ok(Some(t))) {
        Ok(Some(token)) => token,
        Ok(None) => {
            complain("還沒設定，請先執行 delegateai setup");
            return SETUP_NEEDED;
        }
        Err(_) => {
            complain("無法讀取 Token");
            return 1;
        }
    };
    if lock.try_lock_exclusive().is_err() {
        complain("DeleGateAI 已經在執行");
        return 1;
    }
    for signal in [libc::SIGTERM, libc::SIGINT, libc::SIGHUP] {
        unsafe { libc::signal(signal, quit as *const () as libc::sighandler_t) };
    }
    let ui = Ui::default();
    let worker = Worker::start(ui.clone(), token, false, None);
    let mut last = State::default();
    let code = loop {
        if QUIT.load(Ordering::Relaxed) {
            break 0;
        }
        let v = ui.get();
        let state = State::from(&v);
        if state != last {
            if state.status != last.status {
                println!("{}", state.status);
            }
            let _ = state.save();
            last = state;
        }
        match v.phase.as_str() {
            "pair" => {
                complain("還沒配對，請先執行 delegateai setup");
                break SETUP_NEEDED;
            }
            "error" if v.status == crate::hub::DISABLED => break SETUP_NEEDED,
            "error" => break 1,
            _ => {}
        }
        std::thread::sleep(Duration::from_millis(200));
    };
    worker.stop();
    code
}
fn is_running(lock: &File) -> bool {
    let free = lock.try_lock_exclusive().is_ok();
    if free {
        let _ = FileExt::unlock(lock);
    }
    !free
}
fn switch(on: bool) -> &'static str {
    if on {
        "開啟"
    } else {
        "關閉"
    }
}
fn status(lock: &File) {
    let s = State::load();
    if is_running(lock) {
        tell(&format!("● {}", s.status));
        println!("  執行中的任務：{}", s.count);
        for ai in &ai::ALL {
            println!("  {}", ai.state(s.agents.enabled(ai.id)));
        }
    } else {
        tell("○ 沒有在執行");
        if s.phase == "error" {
            println!("  上次停止的原因：{}", s.status);
        }
        if matches!(service::token(), Ok(None)) {
            println!("  還沒設定，請執行 delegateai setup");
        }
    }
    println!("  開機自動啟動：{}", switch(systemd::enabled()));
    println!("  完成通知：{}", switch(notify::enabled()));
    println!(
        "  在 Telegram 授權：{}",
        switch(notify::enabled() && notify::approvals(&service::inbox()))
    );
    if let Some(at) = service::quiet_until() {
        println!("  靜音到 {at}");
    }
}
fn start(lock: &File) -> Result<()> {
    ensure!(
        service::token()?.is_some(),
        "還沒設定，請先執行 delegateai setup"
    );
    ensure!(
        systemd::available(),
        "這台電腦不能使用 systemd 的使用者服務。請改用 delegateai run"
    );
    if !systemd::running() {
        ensure!(
            !is_running(lock),
            "DeleGateAI 已經在別的地方執行，請先結束它"
        );
    }
    systemd::install()?;
    let _ = fs::remove_file(State::file());
    systemd::call(&["restart", UNIT])?;
    let begin = Instant::now();
    loop {
        let s = State::load();
        if s.phase == "ready" {
            tell(&format!("✓ {}，正在背景執行", s.status));
            break;
        }
        ensure!(s.phase != "error", "{}", s.status);
        if begin.elapsed() > Duration::from_secs(20) {
            println!("已經啟動，但還沒連上。用 delegateai status 查看。");
            break;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    if !systemd::enabled() {
        println!("  開機時不會自動啟動，可以在 delegateai 的選單開啟");
    } else if systemd::linger() {
        tell("✓ 開機時會自動啟動，登出後也會繼續執行");
    } else {
        tell("! 登出後會停止。要讓它繼續執行，並在開機時啟動，請執行：");
        println!("  sudo loginctl enable-linger {}", systemd::user());
    }
    Ok(())
}
fn stop(lock: &File) -> Result<()> {
    if systemd::available() {
        systemd::remove()?;
    }
    ensure!(
        !is_running(lock),
        "它不是在背景服務中執行。請到執行 delegateai run 的終端機按 Ctrl+C"
    );
    tell("✓ 已停止，開機時也不會啟動");
    Ok(())
}
fn logs(follow: bool, lines: usize) -> Result<()> {
    let file = systemd::log();
    ensure!(file.exists(), "還沒有紀錄");
    let mut tail = Command::new("tail");
    tail.arg("-n").arg(lines.to_string());
    if follow {
        tail.arg("-F");
    }
    tail.arg(file).status()?;
    Ok(())
}
fn notices(on: bool) -> Result<()> {
    set_notices(on)?;
    tell(&format!("✓ 完成通知已{}", switch(on)));
    Ok(())
}
fn set_notices(on: bool) -> Result<()> {
    let inbox = service::inbox();
    let failed = notify::toggle(on, &inbox, State::load().agents);
    ensure!(
        failed.is_empty(),
        "無法更新 {} 的 hook 設定，原檔未變更",
        failed.join("、")
    );
    if on && notify::approvals(&inbox) {
        notify::set_approvals(true, &inbox)?;
    }
    Ok(())
}
pub(crate) fn quiet_minutes(text: &str) -> Option<i64> {
    if text == "off" {
        return Some(0);
    }
    let (number, unit) = text
        .strip_suffix('h')
        .map(|n| (n, 60))
        .or(text.strip_suffix('m').map(|n| (n, 1)))?;
    let minutes = number.parse::<i64>().ok()?.checked_mul(unit)?;
    (1..=1440).contains(&minutes).then_some(minutes)
}
fn quiet(minutes: i64) -> Result<()> {
    service::set_quiet(minutes)?;
    match service::quiet_until() {
        Some(at) => tell(&format!("✓ 靜音到 {at}")),
        None => tell("✓ 已恢復聲音"),
    }
    Ok(())
}
fn approvals(on: bool) -> Result<()> {
    set_approvals(on)?;
    tell(if on {
        "✓ 電腦的授權會送到 Telegram"
    } else {
        "✓ 授權只在電腦上詢問"
    });
    Ok(())
}
fn set_approvals(on: bool) -> Result<()> {
    // Uses the same hooks as the notices.
    if on && !notify::enabled() {
        set_notices(true)?;
    }
    Ok(notify::set_approvals(on, &service::inbox())?)
}
fn logout(lock: &File) -> Result<()> {
    if !yes(
        "要停止 DeleGateAI、刪除這台電腦上的 Token，並移除通知設定嗎？",
        false,
    )? {
        return Ok(());
    }
    stop(lock)?;
    service::forget_token()?;
    let _ = fs::remove_file(State::file());
    let failed = notify::apply(false, &service::inbox(), Agents::default());
    ensure!(
        failed.is_empty(),
        "Token 已刪除，但無法更新 {} 的 hook 設定",
        failed.join("、")
    );
    tell("✓ 已刪除。配對紀錄與對話仍保留，下次設定可以沿用。");
    println!("  不再使用這個 Bot 的話，也請到 @BotFather 撤銷 Token。");
    Ok(())
}

/// The user's own services, which need no administrator.
mod systemd {
    use super::*;

    fn systemctl(args: &[&str]) -> Command {
        let mut c = Command::new("systemctl");
        c.arg("--user").args(args).stdin(Stdio::null());
        // Missing after `su`, although the service manager may be there.
        if std::env::var_os("XDG_RUNTIME_DIR").is_none() {
            c.env(
                "XDG_RUNTIME_DIR",
                format!("/run/user/{}", unsafe { libc::getuid() }),
            );
        }
        c
    }
    fn ok(args: &[&str]) -> bool {
        systemctl(args)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
    }
    pub fn call(args: &[&str]) -> Result<()> {
        let out = systemctl(args).output()?;
        ensure!(
            out.status.success(),
            "systemd：{}",
            String::from_utf8_lossy(&out.stderr).trim()
        );
        Ok(())
    }
    pub fn available() -> bool {
        ok(&["show-environment"])
    }
    pub fn running() -> bool {
        ok(&["is-active", UNIT])
    }
    pub fn enabled() -> bool {
        ok(&["is-enabled", UNIT])
    }
    pub fn installed() -> bool {
        file().is_ok_and(|f| f.exists())
    }
    /// Whether it also starts with the computer. Leaves it running or stopped.
    pub fn boot(on: bool) -> Result<()> {
        call(&[if on { "enable" } else { "disable" }, UNIT])
    }
    pub fn log() -> PathBuf {
        service::home().join("delegateai.log")
    }
    fn file() -> Result<PathBuf> {
        Ok(dirs::config_dir()
            .context("config directory")?
            .join("systemd/user")
            .join(UNIT))
    }
    /// A value inside double quotes.
    fn quoted(text: &str) -> String {
        text.replace('\\', r"\\")
            .replace('"', "\\\"")
            .replace('%', "%%")
    }
    pub(super) fn unit(program: &str, path: &str, log: &str) -> String {
        format!(
            "[Unit]
Description=DeleGateAI

[Service]
ExecStart=\"{}\" run
# Where claude and codex were found during setup.
Environment=\"PATH={}\"
StandardOutput=append:{}
StandardError=inherit
Restart=on-failure
RestartSec=30
RestartPreventExitStatus={SETUP_NEEDED}

[Install]
WantedBy=default.target
",
            quoted(program).replace('$', "$$"),
            quoted(path),
            log.replace('%', "%%"),
        )
    }
    pub fn install() -> Result<()> {
        let (file, first) = (file()?, !installed());
        fs::create_dir_all(file.parent().unwrap())?;
        let program = std::env::current_exe()?;
        let text = unit(
            &program.to_string_lossy(),
            &std::env::var("PATH")?,
            &log().to_string_lossy(),
        );
        fs::write(&file, text)?;
        // Only says when the connection changed, so starting afresh loses little.
        if fs::metadata(log()).is_ok_and(|m| m.len() > 1 << 20) {
            fs::remove_file(log())?;
        }
        call(&["daemon-reload"])?;
        // An update must not change what the user chose since.
        if first {
            boot(true).inspect_err(|_| {
                let _ = fs::remove_file(file);
            })?
        }
        Ok(())
    }
    pub fn remove() -> Result<()> {
        let file = file()?;
        if file.exists() {
            call(&["disable", "--now", UNIT])?;
            fs::remove_file(file)?;
            call(&["daemon-reload"])?;
        }
        Ok(())
    }
    pub fn user() -> String {
        Command::new("id")
            .arg("-un")
            .output()
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
            .unwrap_or_default()
    }
    /// Let services run without a login, if this user may decide that.
    pub fn linger() -> bool {
        let _ = Command::new("loginctl")
            .args(["--no-ask-password", "enable-linger"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        PathBuf::from("/var/lib/systemd/linger")
            .join(user())
            .exists()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn service_file_survives_odd_paths() {
        let text = systemd::unit("/home/a b/50%/delegateai", "/x \"y\":/$z", "/home/a b/log");
        assert!(text.contains("ExecStart=\"/home/a b/50%%/delegateai\" run\n"));
        assert!(text.contains("Environment=\"PATH=/x \\\"y\\\":/$z\"\n"));
        assert!(text.contains("StandardOutput=append:/home/a b/log\n"));
    }
    #[test]
    fn token_file_is_private() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let file = tempfile::NamedTempFile::new_in(dir.path()).unwrap();
        // What `save_token` relies on.
        let mode = file.as_file().metadata().unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }
}
