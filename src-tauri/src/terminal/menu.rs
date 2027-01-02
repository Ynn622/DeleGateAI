//! What `delegateai` shows by itself: the same choices as the menu bar of the desktop version.
use super::{
    screen::{pick, Picked, Row},
    update::News,
    *,
};
use crate::release::VERSION;
use std::os::unix::process::CommandExt;

const HINT: &str = "↑↓ 選擇　Enter 確定　Esc 離開";
const INNER: &str = "↑↓ 選擇　Enter 確定　Esc 返回";

#[derive(Clone, Copy)]
enum Do {
    Update,
    Quiet,
    Agents,
    Notices,
    Bot,
    Boot,
    Logs,
    Stop,
    Start,
    Front,
}
/// What only changes here. Asking systemd starts a program, so it is not repeated.
struct Service {
    there: bool,
    installed: bool,
    boot: bool,
}
impl Service {
    fn get() -> Self {
        let there = systemd::available();
        Self {
            there,
            installed: there && systemd::installed(),
            boot: there && systemd::enabled(),
        }
    }
}
fn home(lock: &File, service: &Service, news: &News) -> (Vec<String>, Vec<(Do, Row)>) {
    let state = State::load();
    let on = is_running(lock);
    let (new, mut title) = (news.text(), format!("▎DeleGateAI {VERSION}"));
    if new.starts_with("有新版") {
        title += &format!("　{new}");
    }
    let mut head = vec![title];
    if on {
        head.push(format!("● {}　執行中 {}", state.status, state.count));
    } else {
        head.push("○ 沒有在執行".into());
        if state.phase == "error" {
            head.push(format!("  上次停止的原因：{}", state.status));
        }
    }
    let quiet = service::quiet_until().map_or("關閉".into(), |at| format!("到 {at}"));
    let notices = switch(notify::enabled());
    let mut rows = vec![
        (Do::Quiet, Row::new("靜音通知").value(quiet).more()),
        (
            Do::Agents,
            Row::new("AI 助理").value(state.agents.names()).more(),
        ),
        (Do::Notices, Row::new("通知與授權").value(notices).more()),
        (Do::Bot, Row::new("Bot 與連線").more()),
    ];
    if service.installed {
        let boot = Row::new("開機時自動啟動").value(switch(service.boot));
        rows.push((Do::Boot, boot));
    }
    rows.push((Do::Logs, Row::new("查看紀錄")));
    if news.possible() {
        rows.push((Do::Update, Row::new("更新").value(new)));
    }
    rows.push(match (on, service.there) {
        (true, _) => (Do::Stop, Row::new("停止 DeleGateAI")),
        (_, true) => (Do::Start, Row::new("啟動 DeleGateAI")),
        // Such as in a container.
        _ => (Do::Front, Row::new("在這個視窗執行（Ctrl+C 結束）")),
    });
    (head, rows)
}
/// Print what went wrong. The menu continues below it.
fn told(result: Result<()>) {
    if let Err(e) = result {
        tell(&format!("✗ {e}"));
    }
    println!();
}
/// The result is the exit code.
pub fn run(lock: &File) -> Result<i32> {
    let mut at = 0;
    let (mut service, news) = (Service::get(), News::ask());
    loop {
        let picked = pick(&mut at, HINT, || home(lock, &service, &news))?;
        let Picked::Row(action) = picked else {
            return Ok(0);
        };
        let go_on = match action {
            Do::Quiet => quiet_for()?,
            Do::Notices => notices_menu()?,
            Do::Bot => bot(lock)?,
            Do::Agents => {
                told(setup(lock, Change::Agents));
                true
            }
            Do::Boot => {
                if let Err(e) = systemd::boot(!service.boot) {
                    told(Err(e))
                }
                true
            }
            Do::Logs => {
                told(logs(false, 20));
                true
            }
            Do::Update => {
                match update::run(lock) {
                    // The menu of the new version goes on.
                    Ok(Some(program)) => {
                        println!();
                        return Err(Command::new(program).exec().into());
                    }
                    done => told(done.map(|_| ())),
                }
                true
            }
            Do::Stop => {
                told(stop(lock));
                true
            }
            Do::Start => {
                told(start(lock));
                true
            }
            Do::Front => return Ok(serve(lock)),
        };
        if !go_on {
            return Ok(0);
        }
        service = Service::get();
    }
}
// The lists below say whether the menu goes on.

fn quiet_for() -> Result<bool> {
    let picked = pick(&mut 0, INNER, || {
        let mut rows = vec![
            (30, Row::new("30 分鐘")),
            (60, Row::new("1 小時")),
            (120, Row::new("2 小時")),
            (480, Row::new("8 小時")),
        ];
        let mut head = vec![
            "▎靜音通知".into(),
            "這段時間的訊息照收，但手機不響。".into(),
        ];
        if let Some(at) = service::quiet_until() {
            head.push(format!("目前靜音到 {at}"));
            rows.push((0, Row::new("恢復聲音")));
        }
        (head, rows)
    })?;
    if let Picked::Row(minutes) = picked {
        if let Err(e) = service::set_quiet(minutes) {
            told(Err(e))
        }
    }
    Ok(!matches!(picked, Picked::Quit))
}
fn notices_menu() -> Result<bool> {
    let (mut at, mut error) = (0, None::<String>);
    loop {
        let picked = pick(&mut at, INNER, || {
            let on = notify::enabled();
            let asks = on && notify::approvals(&service::inbox());
            let mut head = vec!["▎通知與授權".into()];
            head.extend(error.iter().map(|e| format!("✗ {e}")));
            let rows = vec![
                (
                    (true, !on),
                    Row::new("電腦跑完也通知 Telegram").value(switch(on)),
                ),
                (
                    (false, !asks),
                    Row::new("電腦的授權也能在 Telegram 按").value(switch(asks)),
                ),
            ];
            (head, rows)
        })?;
        let done = match picked {
            Picked::Row((true, on)) => set_notices(on),
            Picked::Row((false, on)) => set_approvals(on),
            Picked::Back => return Ok(true),
            Picked::Quit => return Ok(false),
        };
        error = done.err().map(|e| e.to_string());
    }
}
fn bot(lock: &File) -> Result<bool> {
    let picked = pick(&mut 0, INNER, || {
        let bot = State::load().bot;
        let mut head = vec!["▎Bot 與連線".into()];
        if !bot.is_empty() {
            head.push(format!("https://t.me/{bot}"));
        }
        let mut rows = vec![];
        if systemd::running() {
            rows.push((0, Row::new("重新連線")));
        }
        rows.push((1, Row::new("更換 Bot")));
        rows.push((2, Row::new("刪除 Token 並停止")));
        (head, rows)
    })?;
    match picked {
        Picked::Row(0) => told(start(lock)),
        Picked::Row(1) => told(setup(lock, Change::Bot)),
        Picked::Row(_) => {
            told(logout(lock));
            return Ok(!matches!(service::token(), Ok(None)));
        }
        Picked::Back => {}
        Picked::Quit => return Ok(false),
    }
    Ok(true)
}
