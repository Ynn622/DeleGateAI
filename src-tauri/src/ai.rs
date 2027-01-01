//! The assistants the app knows. docs/ARCHITECTURE.md lists what else a further one needs.
pub struct Ai {
    /// Used in the database, in settings and as the name of the command.
    pub id: &'static str,
    pub name: &'static str,
    pub icon: &'static str,
}
pub const ALL: [Ai; 2] = [
    Ai {
        id: "claude",
        name: "Claude Code",
        icon: "⭐️",
    },
    Ai {
        id: "codex",
        name: "Codex",
        icon: "💻",
    },
];
/// The model behind an answer, the way its maker writes it: `claude-opus-5-6` is
/// Opus 5.6 and `gpt-6.3-astra` is GPT-6.3-Astra.
pub fn model(id: &str) -> String {
    // Without additions such as [1m] or a date.
    let id = id.split('[').next().unwrap_or_default().trim();
    let date = |p: &&str| p.len() == 8 && p.chars().all(|c| c.is_ascii_digit());
    let parts: Vec<&str> = id
        .split('-')
        .filter(|p| !p.is_empty() && !date(p))
        .collect();
    let word = |p: &str| {
        let mut c = p.chars();
        c.next()
            .map(|first| first.to_uppercase().chain(c).collect::<String>())
            .unwrap_or_default()
    };
    let name = match parts.split_first() {
        // Such as <synthetic>, which is no model.
        _ if !id.starts_with(|c: char| c.is_ascii_alphanumeric()) => String::new(),
        Some((&"claude", rest)) if !rest.is_empty() => {
            let (numbers, words): (Vec<&str>, Vec<&str>) = rest
                .iter()
                .partition(|p| p.starts_with(|c: char| c.is_ascii_digit()));
            let words: Vec<_> = words.into_iter().map(word).collect();
            format!("{} {}", words.join(" "), numbers.join("."))
        }
        Some((&"gpt", rest)) => {
            let rest = rest.iter().map(|p| word(p));
            let all: Vec<_> = std::iter::once("GPT".into()).chain(rest).collect();
            all.join("-")
        }
        _ => id.into(),
    };
    name.trim().chars().take(40).collect()
}
/// Shown where a further assistant will go.
#[cfg(feature = "desktop")]
pub const MORE: &str = "更多 AI（規劃中）";

impl Ai {
    /// Whether its command can be started.
    pub fn found(&self) -> bool {
        std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()).any(|dir| {
            ["", ".exe", ".cmd"]
                .iter()
                .any(|ext| dir.join(format!("{}{ext}", self.id)).is_file())
        })
    }
    pub fn state(&self, enabled: bool) -> String {
        let state = match (self.found(), enabled) {
            (false, _) => "找不到指令",
            (_, true) => "使用中",
            (_, false) => "未啟用",
        };
        format!("{} {} · {state}", self.icon, self.name)
    }
}
