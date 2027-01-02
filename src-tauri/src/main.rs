#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod agents;
mod ai;
mod ask;
mod danger;
#[cfg(feature = "desktop")]
mod desktop;
#[cfg_attr(
    not(all(feature = "desktop", target_os = "macos", not(test))),
    allow(dead_code)
)]
mod drawing;
mod hub;
mod images;
mod live;
mod notify;
#[cfg(all(feature = "desktop", target_os = "macos"))]
mod pictures;
mod qr;
mod release;
mod rich;
mod service;
mod store;
mod telegram;
#[cfg(not(feature = "desktop"))]
mod terminal;
#[cfg(test)]
mod tests;
mod watch;

/// Whether a variable describes the Claude session that started this app. Our own tasks
/// would take it for theirs.
fn foreign(name: &str) -> bool {
    name != "CLAUDE_CONFIG_DIR"
        && (["CLAUDE", "MCP_"].iter().any(|p| name.starts_with(p))
            || ["AI_AGENT", "ANTHROPIC_BASE_URL", "CODEX_CLI_PATH"].contains(&name))
}
fn main() {
    if std::env::var_os("CLAUDECODE").is_some() {
        for (name, _) in std::env::vars_os() {
            if foreign(&name.to_string_lossy()) {
                std::env::remove_var(name)
            }
        }
    }
    #[cfg(unix)]
    unsafe {
        libc::umask(0o077);
    }
    let home = dirs::home_dir().unwrap();
    #[cfg(unix)]
    {
        let mut paths = vec![
            "/opt/homebrew/bin".into(),
            "/usr/local/bin".into(),
            home.join(".local/bin"),
        ];
        paths.extend(
            std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
                .filter(|p| p.is_absolute()),
        );
        if let Ok(path) = std::env::join_paths(paths) {
            std::env::set_var("PATH", path)
        }
    }
    let dir = service::home();
    std::fs::create_dir_all(&dir).expect("data dir");
    let lock = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(dir.join("hub.lock"))
        .expect("single instance");
    #[cfg(feature = "desktop")]
    desktop::run(lock);
    #[cfg(not(feature = "desktop"))]
    std::process::exit(terminal::run(lock));
}
