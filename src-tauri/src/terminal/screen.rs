//! Lists to choose from with the arrow keys, drawn where the cursor is.
use anyhow::{Context, Result};
use std::{
    io::{IsTerminal, Write},
    time::Duration,
};

/// Keys arrive one by one and are not shown, until this is dropped.
pub struct Raw(libc::termios);
impl Raw {
    pub fn new() -> Option<Self> {
        unsafe {
            let mut old: libc::termios = std::mem::zeroed();
            if libc::tcgetattr(0, &mut old) != 0 {
                return None;
            }
            let mut new = old;
            // Ctrl+C arrives as a character, so that the terminal is always put back.
            new.c_lflag &= !(libc::ECHO | libc::ICANON | libc::ISIG);
            new.c_cc[libc::VMIN] = 1;
            new.c_cc[libc::VTIME] = 0;
            (libc::tcsetattr(0, libc::TCSANOW, &new) == 0).then_some(Self(old))
        }
    }
}
impl Drop for Raw {
    fn drop(&mut self) {
        unsafe { libc::tcsetattr(0, libc::TCSANOW, &self.0) };
    }
}
/// Whether somebody sits at a terminal that can move the cursor.
pub fn interactive() -> bool {
    std::io::stdin().is_terminal()
        && std::io::stdout().is_terminal()
        && std::env::var("TERM").is_ok_and(|t| !t.is_empty() && t != "dumb")
}

#[derive(Debug, PartialEq)]
enum Key {
    Up,
    Down,
    Enter,
    Back,
    Quit,
    Other,
}
/// `None` is the end of the input. `Some(None)` means nothing came in time.
fn byte(wait: Duration) -> Option<Option<u8>> {
    let mut fd = libc::pollfd {
        fd: 0,
        events: libc::POLLIN,
        revents: 0,
    };
    let mut c = 0u8;
    unsafe {
        if libc::poll(&mut fd, 1, wait.as_millis() as libc::c_int) < 1 {
            return Some(None);
        }
        (libc::read(0, (&raw mut c).cast(), 1) == 1).then_some(Some(c))
    }
}
fn key(mut next: impl FnMut(Duration) -> Option<Option<u8>>) -> Option<Key> {
    // Long enough for the rest of an arrow key over a slow connection.
    let rest = Duration::from_millis(100);
    Some(match next(Duration::from_secs(2)) {
        None | Some(Some(3 | 4)) => Key::Quit,
        Some(None) => return None,
        Some(Some(b'\r' | b'\n')) => Key::Enter,
        Some(Some(27)) => match next(rest) {
            Some(Some(b'[' | b'O')) => loop {
                match next(rest) {
                    Some(Some(b'A')) => break Key::Up,
                    Some(Some(b'B')) => break Key::Down,
                    // Numbers, such as in Delete, come before the last character.
                    Some(Some(b'0'..=b'?')) => {}
                    _ => break Key::Other,
                }
            },
            Some(None) | None => Key::Back,
            _ => Key::Other,
        },
        _ => Key::Other,
    })
}

/// Columns the terminal uses for a text.
fn width(text: &str) -> usize {
    let wide = |c| {
        matches!(c, '\u{1100}'..='\u{115f}' | '\u{2e80}'..='\u{a4cf}' | '\u{ac00}'..='\u{d7a3}'
            | '\u{f900}'..='\u{faff}' | '\u{fe30}'..='\u{fe6f}' | '\u{ff00}'..='\u{ff60}'
            | '\u{ffe0}'..='\u{ffe6}' | '\u{1f300}'..='\u{1faff}' | '\u{20000}'..)
    };
    text.chars().map(|c| 1 + usize::from(wide(c))).sum()
}
fn cut(text: &str, columns: usize) -> String {
    let mut out = String::new();
    for c in text.chars() {
        if width(&out) + width(c.encode_utf8(&mut [0; 4])) > columns {
            break;
        }
        out.push(c);
    }
    out
}
fn size() -> (usize, usize) {
    let mut s: libc::winsize = unsafe { std::mem::zeroed() };
    let ok = unsafe { libc::ioctl(1, libc::TIOCGWINSZ, &mut s) } == 0;
    if ok && s.ws_col > 0 && s.ws_row > 0 {
        (s.ws_col.into(), s.ws_row.into())
    } else {
        (80, 24)
    }
}

pub struct Row {
    label: String,
    value: String,
    more: bool,
}
impl Row {
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            value: String::new(),
            more: false,
        }
    }
    pub fn value(mut self, value: impl Into<String>) -> Self {
        self.value = value.into();
        self
    }
    /// It leads to another list.
    pub fn more(mut self) -> Self {
        self.more = true;
        self
    }
}
/// The lines of a list, and which of them is the chosen row.
fn lines(head: &[String], rows: &[&Row], at: usize, hint: &str) -> (Vec<String>, usize) {
    let column = rows.iter().map(|r| width(&r.label)).max().unwrap_or(0) + 3;
    let mut out = head.to_vec();
    out.push(String::new());
    let chosen = out.len() + at;
    for (n, row) in rows.iter().enumerate() {
        let mut line = format!("{} {}", if n == at { "❯" } else { " " }, row.label);
        if row.more || !row.value.is_empty() {
            line += &" ".repeat(column - width(&row.label));
            line += &row.value;
        }
        if row.more {
            line += if row.value.is_empty() { "›" } else { "  ›" };
        }
        out.push(line)
    }
    out.push(String::new());
    out.push(hint.into());
    (out, chosen)
}

struct Screen {
    _raw: Raw,
    drawn: usize,
    last: String,
}
impl Screen {
    fn new() -> Result<Self> {
        let raw = Raw::new().context("這個終端機不能用選單，請改用 delegateai help 列出的指令")?;
        print!("\x1b[?25l");
        Ok(Self {
            _raw: raw,
            drawn: 0,
            last: String::new(),
        })
    }
    fn erase(&mut self) {
        if self.drawn > 0 {
            print!("\x1b[{}A\r\x1b[J", self.drawn);
            self.drawn = 0;
        }
    }
    fn draw(&mut self, (lines, chosen): (Vec<String>, usize)) {
        let (columns, height) = size();
        // A line that wraps, or a list that scrolls, could not be erased again.
        let most = height.saturating_sub(1).max(1);
        let skip = (chosen + 1)
            .saturating_sub(most)
            .min(lines.len().saturating_sub(most));
        let mut text = String::new();
        let last = lines.len() - 1;
        let shown = lines.iter().enumerate().skip(skip).take(most);
        let count = shown.len();
        for (n, line) in shown {
            let line = cut(line, columns.saturating_sub(1));
            text += &match n {
                n if n == chosen => format!("\x1b[1;36m{line}\x1b[0m\n"),
                0 => format!("\x1b[1m{line}\x1b[0m\n"),
                n if n == last => format!("\x1b[2m{line}\x1b[0m\n"),
                _ => format!("{line}\n"),
            };
        }
        if text != self.last {
            self.erase();
            print!("{text}");
            let _ = std::io::stdout().flush();
            self.drawn = count;
            self.last = text;
        }
    }
}
impl Drop for Screen {
    fn drop(&mut self) {
        self.erase();
        print!("\x1b[?25h");
        let _ = std::io::stdout().flush();
    }
}

pub enum Picked<T> {
    Row(T),
    Back,
    Quit,
}
/// Show a list until something is chosen, then remove it again. `view` gives the heading
/// and the rows, and is asked again every two seconds. `at` is where the mark starts.
pub fn pick<T>(
    at: &mut usize,
    hint: &str,
    mut view: impl FnMut() -> (Vec<String>, Vec<(T, Row)>),
) -> Result<Picked<T>> {
    let mut screen = Screen::new()?;
    let (mut head, mut rows) = view();
    loop {
        *at = (*at).min(rows.len() - 1);
        let shown: Vec<&Row> = rows.iter().map(|r| &r.1).collect();
        screen.draw(lines(&head, &shown, *at, hint));
        match key(byte) {
            Some(Key::Up) => *at = at.checked_sub(1).unwrap_or(rows.len() - 1),
            Some(Key::Down) => *at = (*at + 1) % rows.len(),
            // Always the row that is on the screen.
            Some(Key::Enter) => return Ok(Picked::Row(rows.swap_remove(*at).0)),
            Some(Key::Back) => return Ok(Picked::Back),
            Some(Key::Quit) => return Ok(Picked::Quit),
            Some(Key::Other) => {}
            None => (head, rows) = view(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn read(bytes: &[u8]) -> Vec<Option<Key>> {
        let mut left = bytes.iter().copied().peekable();
        let mut out = vec![];
        while left.peek().is_some() {
            out.push(key(|_| Some(left.next())));
        }
        out
    }
    #[test]
    fn keys_are_told_apart() {
        use Key::*;
        let keys = |b| read(b).into_iter().flatten().collect::<Vec<_>>();
        // Terminals send arrows in two ways.
        assert_eq!(keys(b"\x1b[A\x1b[B\x1bOA\x1bOB"), [Up, Down, Up, Down]);
        assert_eq!(keys(b"\r\n"), [Enter, Enter]);
        assert_eq!(keys(b"\x03\x04"), [Quit, Quit]);
        assert_eq!(keys(b"\x1b"), [Back]);
        // Delete, a changed arrow and letters do nothing, and leave nothing behind.
        assert_eq!(keys(b"\x1b[3~\x1b[1;5Cx\r"), [Other, Other, Other, Enter]);
        assert_eq!(key(|_| None), Some(Quit));
        assert_eq!(key(|_| Some(None)), None);
    }
    #[test]
    fn values_line_up_beside_wide_letters() {
        assert_eq!((width("靜音 a"), width("●❯›")), (6, 3));
        assert_eq!(cut("靜音通知", 5), "靜音");
        let rows = [
            Row::new("靜音通知").value("關閉").more(),
            Row::new("AI 助理").value("Codex"),
            Row::new("離開"),
        ];
        let rows: Vec<&Row> = rows.iter().collect();
        let (out, chosen) = lines(&["標題".into()], &rows, 1, "提示");
        assert_eq!(
            out,
            [
                "標題",
                "",
                "  靜音通知   關閉  ›",
                "❯ AI 助理    Codex",
                "  離開",
                "",
                "提示"
            ]
        );
        assert_eq!(chosen, 3);
    }
}
