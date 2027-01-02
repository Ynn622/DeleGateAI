//! The menu bar icon and the setup window.
use crate::{
    ai, live, notify, qr, release,
    service::{self, Ui, View, Worker},
    telegram::{self, Agents},
};
use std::{sync::Mutex, time::Duration};
use tauri::{
    image::Image,
    menu::{CheckMenuItem, IconMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu},
    tray::TrayIconBuilder,
    AppHandle, Manager, WebviewUrl, WebviewWindowBuilder,
};
use tauri_plugin_autostart::ManagerExt;
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons};

const QUIET: &str = "靜音通知";
const PAUSED: &str = "paused";
const PAUSE: &str = "暫停 DeleGateAI";

/// The pictures beside the menu's own rows. Only macOS paints them to suit the menu.
macro_rules! picture {
    ($name:literal) => {
        cfg!(target_os = "macos")
            .then(|| Image::from_bytes(include_bytes!(concat!("../icons/menu/", $name, ".png"))))
            .transpose()
    };
}

struct Desktop {
    ui: Ui,
    worker: Mutex<Option<Worker>>,
}
impl Desktop {
    fn stop(&self) {
        if let Some(worker) = self.worker.lock().unwrap().take() {
            worker.stop()
        }
    }
    fn connect(&self, token: String, replace: bool, selected: Option<Agents>) {
        let mut slot = self.worker.lock().unwrap();
        if let Some(worker) = slot.take() {
            worker.stop()
        }
        if self.paused() {
            self.ui.resume()
        }
        *slot = Some(Worker::start(self.ui.clone(), token, replace, selected));
    }
    fn paused(&self) -> bool {
        self.ui.get().phase == PAUSED
    }
    /// Nothing in either direction until `restore`. The computer asks by itself meanwhile.
    fn pause(&self) {
        self.stop();
        // Without this folder the hooks leave no notes, which would all arrive later.
        let _ = std::fs::remove_dir_all(service::inbox());
        self.ui
            .update(PAUSED, "已暫停，手機收不到也傳不進來", 3, |_| {})
    }
    fn notify(&self, on: bool) -> Result<(), String> {
        let failed = notify::toggle(on, &service::inbox(), self.ui.get().agents);
        self.ui.notify(notify::enabled());
        if !failed.is_empty() {
            let text = format!("無法更新 {} 的 hook 設定，原檔未變更", failed.join("、"));
            self.ui.status(&text);
            return Err(text);
        }
        self.ui.status(if on {
            // Turning notices off removed this folder.
            let inbox = service::inbox();
            if notify::approvals(&inbox) {
                let _ = notify::set_approvals(true, &inbox);
            }
            "完成通知已開啟"
        } else {
            "完成通知已關閉"
        });
        // Belongs to the same switch, but the menu must not wait for it.
        let ui = self.ui.clone();
        let claude = on && ui.get().agents.claude;
        std::thread::spawn(move || {
            match live::sync(&service::claude_home(), &service::plugin(), claude) {
                Ok(true) => ui.status("完成通知已開啟，請重新打開 Claude"),
                Ok(false) => {}
                Err(_) => ui.status("無法更新 Claude 外掛，請確認 claude 指令可用"),
            }
        });
        Ok(())
    }
    fn restore(&self) {
        match service::token() {
            Ok(Some(t)) => self.connect(t, false, None),
            Ok(None) => self.ui.update("new", "首次設定", 1, |_| {}),
            Err(_) => self
                .ui
                .update("error", "無法讀取系統憑證庫，請檢查權限", 3, |_| {}),
        }
    }
}
#[tauri::command]
fn snapshot(state: tauri::State<Desktop>) -> View {
    state.ui.get()
}
#[tauri::command(async)]
fn connect(state: tauri::State<Desktop>, token: String, agents: Agents) -> Result<(), String> {
    if !agents.valid() {
        return Err("請至少勾選一個 AI。".into());
    }
    if state.ui.get().count > 0 {
        return Err("請先等目前的任務完成。".into());
    }
    if !telegram::secret(&token) {
        return Err("請只貼上 BotFather 提供的完整 Token。".into());
    }
    state.connect(token, true, Some(agents));
    Ok(())
}
#[tauri::command(async)]
fn set_agents(state: tauri::State<Desktop>, agents: Agents) -> Result<(), String> {
    if !agents.valid() {
        return Err("請至少勾選一個 AI。".into());
    }
    let view = state.ui.get();
    if view.phase != "ready" || view.count > 0 {
        return Err("請在連線完成、沒有執行中任務時儲存。".into());
    }
    if agents == view.agents {
        state.ui.page(5);
        return Ok(());
    }
    let token = service::token()
        .ok()
        .flatten()
        .ok_or("無法讀取原有 Token，請檢查憑證庫。")?;
    state.connect(token, false, Some(agents));
    Ok(())
}
#[tauri::command]
fn enable_notify(state: tauri::State<Desktop>) -> Result<(), String> {
    state.notify(true)?;
    state.ui.page(8);
    Ok(())
}
#[tauri::command]
fn approve(state: tauri::State<Desktop>, challenge: String, allow: bool) {
    state.ui.approve(&challenge, allow)
}
#[tauri::command]
fn telegram_link(state: tauri::State<Desktop>, father: bool) -> Result<(), String> {
    let name = if father {
        "BotFather".into()
    } else {
        state.ui.get().bot
    };
    if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return Err("Bot 名稱無效".into());
    }
    let link = state.ui.get().link;
    let link = if father || link.is_empty() {
        format!("https://t.me/{name}")
    } else {
        link
    };
    open::that(link).map_err(|_| "無法開啟 Telegram".into())
}
#[tauri::command]
fn pairing_qr(state: tauri::State<Desktop>) -> Option<Vec<String>> {
    let link = state.ui.get().link;
    (!link.is_empty()).then(|| qr::rows(&link))?
}
#[tauri::command]
fn dismiss(window: tauri::WebviewWindow) {
    let _ = window.close();
}
fn show(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("setup") {
        let _ = w.show();
        let _ = w.set_focus();
        return;
    }
    let built = WebviewWindowBuilder::new(app, "setup", WebviewUrl::App("index.html".into()))
        .title("DeleGateAI · 設定")
        .inner_size(720., 526.)
        // The click that brings the window forward also counts.
        .accept_first_mouse(true)
        .resizable(false)
        .center()
        .build();
    if built.is_err() {
        app.state::<Desktop>().ui.status("設定視窗無法開啟");
        return;
    }
    // While the menu is still closing, macOS may leave a new window behind the others. Ask
    // again a moment later, like a second click would.
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(200));
        let handle = app.clone();
        let _ = app.run_on_main_thread(move || {
            if let Some(w) = handle.get_webview_window("setup") {
                let _ = w.show();
                let _ = w.set_focus();
            }
        });
    });
}
fn request_page(app: &AppHandle, n: u8) {
    let desktop = app.state::<Desktop>();
    let phase = desktop.ui.get().phase;
    desktop.ui.page(if phase == "confirm" { 4 } else { n });
    show(app)
}
/// Homebrew has to replace what it installed. Others download the new version.
fn update(app: &AppHandle) {
    const COMMAND: &str = "brew update && brew upgrade delegateai";
    let brewed = std::env::current_exe().is_ok_and(|p| p.to_string_lossy().contains("/Cellar/"));
    if !brewed {
        if open::that(release::LATEST).is_err() {
            app.state::<Desktop>().ui.status("無法開啟下載頁面")
        }
        return;
    }
    let handle = app.clone();
    app.dialog()
        .message(format!(
            "請在終端機執行：\n\n{COMMAND}\n\n完成後結束 DeleGateAI，再重新打開。"
        ))
        .title("更新 DeleGateAI")
        .buttons(MessageDialogButtons::OkCancelCustom(
            "複製指令".into(),
            "取消".into(),
        ))
        .show(move |copy| {
            if copy && !copied(COMMAND) {
                handle.state::<Desktop>().ui.status("無法複製更新指令")
            }
        })
}
fn copied(text: &str) -> bool {
    use std::{io::Write, process};
    let program = process::Command::new("pbcopy")
        .stdin(process::Stdio::piped())
        .spawn();
    program.is_ok_and(|mut p| {
        let given = p.stdin.take().map(|mut i| i.write_all(text.as_bytes()));
        matches!(given, Some(Ok(()))) && p.wait().is_ok_and(|s| s.success())
    })
}
/// Looks once a day, and sooner while there is no network.
fn watch_releases(row: MenuItem<tauri::Wry>) {
    std::thread::spawn(move || loop {
        let found = release::newest();
        let hours = if found.is_some() { 24 } else { 1 };
        if let Some(version) = found.filter(|v| release::newer(v)) {
            let _ = row.set_text(format!("更新到 {version}…（目前 {}）", release::VERSION));
            let _ = row.set_enabled(true);
        }
        std::thread::sleep(Duration::from_secs(hours * 3600));
    });
}
/// Homebrew removes the folder of the old version on an upgrade, and the login item
/// would point nowhere. Its `opt` link always leads to the installed version.
fn steady_path(text: &str) -> Option<String> {
    let (before, rest) = text.split_once("/Cellar/")?;
    let mut parts = rest.splitn(3, '/');
    let (name, _version, inside) = (parts.next()?, parts.next()?, parts.next()?);
    Some(format!("{before}/opt/{name}/{inside}"))
}
fn steady_login() {
    let Some(file) = dirs::home_dir().map(|h| h.join("Library/LaunchAgents/DeleGateAI.plist"))
    else {
        return;
    };
    if let Some(text) = std::fs::read_to_string(&file)
        .ok()
        .and_then(|t| steady_path(&t))
    {
        let _ = std::fs::write(file, text);
    }
}
fn setup(app: &mut tauri::App) -> Result<(), Box<dyn std::error::Error>> {
    #[cfg(target_os = "macos")]
    {
        app.set_activation_policy(tauri::ActivationPolicy::Accessory);
        crate::pictures::show();
    }
    let h = app.handle().clone();
    let ui = Ui::default();
    ui.notify(notify::enabled());
    app.manage(Desktop {
        ui: ui.clone(),
        worker: Mutex::new(None),
    });
    let item = |id: &str, label: &str, enabled: bool| {
        MenuItem::with_id(&h, id, label, enabled, None::<&str>)
    };
    let check = |id: &str, label: &str, enabled: bool, on: bool| {
        CheckMenuItem::with_id(&h, id, label, enabled, on, None::<&str>)
    };
    let line = || PredefinedMenuItem::separator(&h);
    let status = item("status", "正在啟動", false)?;
    let count = item("count", "執行中 0", false)?;
    let pause = IconMenuItem::with_id(&h, "pause", PAUSE, false, None, None::<&str>)?;
    pause.set_icon_templated(picture!("pause")?)?;

    let agents = Submenu::new(&h, "AI 助理", true)?;
    let mut rows = vec![];
    for ai in &ai::ALL {
        let row = item(ai.id, &ai.state(false), false)?;
        agents.append(&row)?;
        rows.push((ai, row));
    }
    agents.append(&item("more", ai::MORE, false)?)?;
    agents.append(&line()?)?;
    agents.append(&item("agents", "選擇 AI 助理…", true)?)?;

    let desktop_notice = check(
        "notify",
        "電腦跑完也通知 Telegram",
        cfg!(unix),
        notify::enabled(),
    )?;
    let approvals = check(
        "approvals",
        "電腦的授權也能在 Telegram 按",
        cfg!(unix),
        notify::approvals(&service::inbox()),
    )?;
    let notices = Submenu::with_items(&h, "通知與授權", true, &[&desktop_notice, &approvals])?;

    let loud = item("quiet0", "恢復聲音", false)?;
    let quiet = Submenu::with_items(
        &h,
        QUIET,
        true,
        &[
            &item("quiet30", "30 分鐘", true)?,
            &item("quiet60", "1 小時", true)?,
            &item("quiet120", "2 小時", true)?,
            &item("quiet480", "8 小時", true)?,
            &line()?,
            &loud,
        ],
    )?;
    quiet.set_icon_templated(picture!("quiet")?)?;
    let bot = Submenu::with_items(
        &h,
        "Bot 與連線",
        true,
        &[
            &item("retry", "重新連線", true)?,
            &item("pair", "顯示配對指令", true)?,
            &item("token", "設定新 Bot Token…", true)?,
            &line()?,
            &item("guide", "建立 Bot 與配對教學…", true)?,
        ],
    )?;
    let login = check(
        "login",
        "登入時自動啟動",
        true,
        h.autolaunch().is_enabled().unwrap_or(false),
    )?;
    let version = item("version", &format!("版本 {}", release::VERSION), false)?;
    let menu = Menu::with_items(
        app,
        &[
            &status,
            &count,
            &line()?,
            &pause,
            &quiet,
            &line()?,
            &agents,
            &notices,
            &bot,
            &line()?,
            &login,
            &line()?,
            &version,
            &item("quit", "結束 DeleGateAI", true)?,
        ],
    )?;
    // macOS paints the one-colour icon to suit the menu bar. Others show it as it is.
    let icon = |paused: bool, quiet: bool| {
        Image::from_bytes(match (cfg!(target_os = "macos"), paused, quiet) {
            (true, true, _) => include_bytes!("../icons/tray-paused.png").as_slice(),
            (true, _, true) => include_bytes!("../icons/tray-quiet.png").as_slice(),
            (true, ..) => include_bytes!("../icons/tray.png").as_slice(),
            (_, true, _) => include_bytes!("../icons/icon-paused.png").as_slice(),
            (_, _, true) => include_bytes!("../icons/icon-quiet.png").as_slice(),
            _ => include_bytes!("../icons/icon.png").as_slice(),
        })
    };
    let notice_item = desktop_notice.clone();
    let tray = TrayIconBuilder::new()
        .icon_templated(icon(false, false)?)
        .tooltip("DeleGateAI")
        .menu(&menu)
        .show_menu_on_left_click(true)
        .on_menu_event(move |app, event| {
            let d = app.state::<Desktop>();
            match event.id().as_ref() {
                "guide" => request_page(app, 1),
                "agents" => request_page(app, if d.ui.get().phase == "ready" { 7 } else { 6 }),
                "token" => request_page(app, 6),
                "pair" => {
                    let v = d.ui.get();
                    request_page(
                        app,
                        if v.phase == "pair" || v.phase == "confirm" {
                            4
                        } else if v.phase == "ready" {
                            5
                        } else {
                            3
                        },
                    )
                }
                "retry" => {
                    d.restore();
                    if d.ui.get().phase == "new" {
                        show(app)
                    }
                }
                "pause" if d.paused() => d.restore(),
                "pause" => match d.ui.get().count {
                    0 => d.pause(),
                    n => {
                        let app = app.clone();
                        app.dialog()
                            .message(format!(
                                "有 {n} 個任務正在執行，現在暫停會中斷。恢復後可以在 Telegram 按「仍要執行」重做。"
                            ))
                            .title("暫停 DeleGateAI？")
                            .buttons(MessageDialogButtons::OkCancelCustom(
                                "中斷並暫停".into(),
                                "取消".into(),
                            ))
                            .show(move |sure| {
                                if sure {
                                    app.state::<Desktop>().pause()
                                }
                            })
                    }
                },
                "notify" => {
                    let on = desktop_notice.is_checked().unwrap_or(false);
                    let ok = d.notify(on).is_ok();
                    let _ = desktop_notice.set_checked(d.ui.get().notify);
                    if on && ok {
                        request_page(app, 8)
                    }
                }
                "approvals" => {
                    let on = approvals.is_checked().unwrap_or(false);
                    let inbox = service::inbox();
                    // Uses the same hooks as the notices.
                    let ok = (!on || d.ui.get().notify || d.notify(true).is_ok())
                        && notify::set_approvals(on, &inbox).is_ok();
                    d.ui.status(match (ok, on) {
                        (false, _) => "無法更新 Telegram 授權設定",
                        (_, true) => "電腦的授權會送到 Telegram",
                        (_, false) => "授權只在電腦上詢問",
                    });
                    let _ = approvals.set_checked(notify::approvals(&inbox));
                }
                id if id.starts_with("quiet") => {
                    let minutes = id[5..].parse().unwrap_or(0);
                    if service::set_quiet(minutes).is_err() {
                        d.ui.status("無法更新靜音設定，請檢查資料夾權限")
                    }
                }
                "login" => {
                    let manager = app.autolaunch();
                    let result = if login.is_checked().unwrap_or(false) {
                        manager.enable().map(|()| steady_login())
                    } else {
                        manager.disable()
                    };
                    if result.is_err() {
                        d.ui.status("無法更新登入項目，請檢查系統設定");
                    }
                    let _ = login.set_checked(manager.is_enabled().unwrap_or(false));
                }
                "version" => update(app),
                "quit" => {
                    d.stop();
                    app.exit(0)
                }
                _ => {}
            }
        })
        .build(app)?;
    watch_releases(version);
    let desktop = app.state::<Desktop>();
    desktop.restore();
    if desktop.ui.get().phase == "new" {
        show(&h)
    }
    std::thread::spawn(move || {
        let mut prev = (String::new(), 0, String::new(), 0);
        let mut shown = None;
        let mut silent = None;
        let mut drawn = (false, false);
        loop {
            let v = ui.get();
            let until = telegram::quiet(&service::quiet_file());
            if silent != until {
                silent = until;
                let label = service::quiet_until();
                let _ = loud.set_enabled(label.is_some());
                let _ = quiet.set_text(label.map_or(QUIET.into(), |l| format!("{QUIET}：到 {l}")));
            }
            let state = (v.phase == PAUSED, silent.is_some());
            if drawn != state {
                drawn = state;
                if let Ok(icon) = icon(state.0, state.1) {
                    let _ = tray.set_icon_templated(Some(icon));
                }
            }
            if prev.0 != v.status {
                let _ = status.set_text(&v.status);
            }
            if prev.2 != v.phase {
                let paused = v.phase == PAUSED;
                let (label, icon) = if paused {
                    ("恢復 DeleGateAI", picture!("resume"))
                } else {
                    (PAUSE, picture!("pause"))
                };
                let _ = pause.set_text(label);
                let _ = pause.set_icon_templated(icon.ok().flatten());
                let _ = pause.set_enabled(matches!(v.phase.as_str(), PAUSED | "ready"));
                // Switching these on would let the hooks wait for a phone that gets nothing.
                let _ = notices.set_enabled(!paused);
            }
            if prev.3 != v.revision {
                let _ = notice_item.set_checked(v.notify);
            }
            if shown != Some(v.agents) {
                shown = Some(v.agents);
                for (ai, row) in &rows {
                    let _ = row.set_text(ai.state(v.agents.enabled(ai.id)));
                }
            }
            if prev.1 != v.count {
                let _ = count.set_text(format!("執行中 {}", v.count));
            }
            if prev.3 != v.revision && matches!(v.phase.as_str(), "pair" | "confirm" | "error") {
                let handle = h.clone();
                let _ = h.run_on_main_thread(move || show(&handle));
            }
            prev = (v.status, v.count, v.phase, v.revision);
            std::thread::sleep(Duration::from_millis(600));
        }
    });
    Ok(())
}
/// `lock` is held for as long as the app runs.
pub fn run(lock: std::fs::File) {
    let application = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            if app.try_state::<Desktop>().is_some() {
                show(app)
            }
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_autostart::Builder::new().build())
        .invoke_handler(tauri::generate_handler![
            snapshot,
            set_agents,
            enable_notify,
            connect,
            approve,
            telegram_link,
            pairing_qr,
            dismiss
        ])
        .setup(move |app| {
            fs2::FileExt::try_lock_exclusive(&lock).map_err(|_| "請先退出舊版 DeleGateAI")?;
            app.manage(lock);
            setup(app)
        })
        .build(tauri::generate_context!())
        .expect("DeleGateAI");
    application.run(|app, event| match event {
        tauri::RunEvent::ExitRequested {
            api, code: None, ..
        } => api.prevent_exit(),
        // Opening the app again is the way back in when the tray icon is hidden.
        #[cfg(target_os = "macos")]
        tauri::RunEvent::Reopen { .. } => show(app),
        tauri::RunEvent::Exit => app.state::<Desktop>().stop(),
        _ => {}
    })
}

#[cfg(test)]
#[test]
fn login_survives_a_homebrew_upgrade() {
    let old = "<array><string>/opt/homebrew/Cellar/delegateai/0.10.1/DeleGateAI.app/Contents/MacOS/DeleGateAI</string></array>";
    let new = "<array><string>/opt/homebrew/opt/delegateai/DeleGateAI.app/Contents/MacOS/DeleGateAI</string></array>";
    assert_eq!(steady_path(old).as_deref(), Some(new));
    assert_eq!(steady_path("/Applications/DeleGateAI.app/Contents"), None);
}
