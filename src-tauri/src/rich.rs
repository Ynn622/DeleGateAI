//! Prepare assistant answers (GitHub-style Markdown) for Telegram Rich Messages.
//! A stored message starts with our own plain heading, the rest is the answer. The
//! heading is one bold line, or lines from `report` that mark their bold parts.

use regex::{Captures, Regex};
use std::sync::LazyLock;

/// Telegram allows 32768 characters and 500 blocks per message. Stay well below.
const UNITS: usize = 12_000;
const LINES: usize = 250;

/// Opening or closing code fence: marker character and length.
fn fence(line: &str) -> Option<(char, usize)> {
    let line = line.trim_start();
    let mark = line.chars().next().filter(|c| matches!(c, '`' | '~'))?;
    let len = line.chars().take_while(|c| *c == mark).count();
    // An inline span such as ```x``` is not a fence.
    (len >= 3 && !(mark == '`' && line[len..].contains('`'))).then_some((mark, len))
}
#[derive(Default, Clone)]
struct Fence(Option<(char, usize, String)>);
impl Fence {
    /// Returns true when the line belongs to a code block, fences included.
    fn feed(&mut self, line: &str) -> bool {
        let found = fence(line);
        match (&self.0, found) {
            (None, Some((c, n))) => {
                self.0 = Some((c, n, line.trim_end().into()));
                true
            }
            (None, None) => false,
            (Some((open, len, _)), Some((c, n)))
                if c == *open && n >= *len && line.trim().chars().all(|x| x == c) =>
            {
                self.0 = None;
                true
            }
            _ => true,
        }
    }
    fn close(&self) -> Option<String> {
        self.0.as_ref().map(|(c, n, _)| c.to_string().repeat(*n))
    }
}
/// Split at line ends, preferring blank lines. A cut code block is closed and reopened.
pub fn chunks(text: &str) -> Vec<String> {
    split(text, UNITS, LINES)
}
fn split(text: &str, units: usize, lines: usize) -> Vec<String> {
    let size = |s: &str| s.encode_utf16().count();
    let mut out: Vec<String> = vec![];
    let mut buf = String::new();
    let mut count = 0;
    let mut state = Fence::default();
    for line in text.split_inclusive('\n') {
        // A single huge line has no better place to break.
        let mut pieces = vec![String::new()];
        for c in line.chars() {
            if size(pieces.last().unwrap()) + c.len_utf16() > units / 2 {
                pieces.push(String::new())
            }
            pieces.last_mut().unwrap().push(c)
        }
        for piece in pieces {
            let full = size(&buf) + size(&piece) > units || count >= lines;
            let tidy = piece.trim().is_empty()
                && state.0.is_none()
                && (size(&buf) > units * 4 / 5 || count > lines * 4 / 5);
            if (full || tidy) && !buf.trim().is_empty() {
                let mut done = std::mem::take(&mut buf);
                if let Some((_, _, open)) = &state.0 {
                    if !done.ends_with('\n') {
                        done.push('\n')
                    }
                    done += &state.close().unwrap();
                    buf = format!("{open}\n");
                }
                out.push(done);
                count = 0;
            }
            buf += &piece;
        }
        count += 1;
        state.feed(line);
    }
    if !buf.trim().is_empty() || out.is_empty() {
        out.push(buf)
    }
    out
}
/// The beginning of a long answer, with any open code block closed.
pub fn clip(text: &str, units: usize) -> String {
    // `split` may break a little early, which must not cut a text that fits.
    if text.encode_utf16().count() <= units && text.lines().count() <= LINES {
        return text.trim_end().into();
    }
    let first = split(text, units, LINES).swap_remove(0);
    format!("{}\n\n…", first.trim_end())
}
fn literal(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        match c {
            '<' => out += "&lt;",
            '&' => out += "&amp;",
            '\\' | '*' | '_' | '[' | ']' | '`' | '~' | '|' | '$' | '=' | '#' | '!' => {
                out.push('\\');
                out.push(c)
            }
            _ => out.push(c),
        }
    }
    out
}
/// `[label](target)` at the start of `s`: label, target and total length.
fn link(s: &str) -> Option<(&str, &str, usize)> {
    let mut depth = 0;
    let end = s.char_indices().find_map(|(i, c)| {
        match c {
            '[' => depth += 1,
            ']' => depth -= 1,
            _ => {}
        }
        (depth == 0).then_some(i)
    })?;
    let rest = s[end + 1..].strip_prefix('(')?;
    let mut depth = 1;
    let close = rest.char_indices().find_map(|(i, c)| {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            _ => {}
        }
        (depth == 0).then_some(i)
    })?;
    Some((&s[1..end], &rest[..close], end + 2 + close + 1))
}
/// Telegram reads extra syntax (HTML, media, formulas, spoilers) that answers do
/// not intend. Neutralise it outside code, and drop links to local files.
fn inline(line: &str) -> String {
    let table = line.trim_start().starts_with('|');
    let mut out = String::new();
    let mut rest = line;
    while let Some(c) = rest.chars().next() {
        let mut used = c.len_utf8();
        match c {
            '\\' => {
                used += rest[1..].chars().next().map_or(0, char::len_utf8);
                out += &rest[..used]
            }
            '`' => {
                let run = rest.len() - rest.trim_start_matches('`').len();
                let mark = &rest[..run];
                let mut from = run;
                used = run;
                while let Some(i) = rest[from..].find('`') {
                    let at = from + i;
                    let tail = &rest[at..];
                    let n = tail.len() - tail.trim_start_matches('`').len();
                    from = at + n;
                    if &tail[..n] == mark {
                        used = from;
                        break;
                    }
                }
                out += &rest[..used]
            }
            '<' if rest.starts_with("<https://") || rest.starts_with("<http://") => out.push(c),
            '<' => out += "&lt;",
            '!' if rest.starts_with("![") => {
                // A local picture is sent by itself, if at all. Only its name stays here.
                let local = link(&rest[1..]).filter(|l| !l.1.starts_with("http"));
                if let Some((label, _, len)) = local {
                    if !label.trim().is_empty() {
                        out += &format!("🖼 {}", inline(label))
                    }
                    used += len
                }
            }
            '[' => match link(rest) {
                Some((label, target, len)) => {
                    let web = ["https://", "http://", "mailto:"]
                        .iter()
                        .any(|p| target.starts_with(p));
                    let label = inline(label);
                    if web {
                        out += &format!("[{label}]({target})")
                    } else {
                        out += &label
                    }
                    used = len
                }
                None => out.push(c),
            },
            '$' if rest[1..].starts_with(|c: char| c.is_ascii_digit()) => out += "\\$",
            '|' if !table && rest.starts_with("||") => {
                out += "\\|\\|";
                used = 2
            }
            '=' if rest.starts_with("==") => {
                let run = rest.len() - rest.trim_start_matches('=').len();
                out += &"\\=".repeat(run);
                used = run
            }
            _ => out.push(c),
        }
        rest = &rest[used..];
    }
    out
}
/// Telegram centres headings and has no setting for it, so show them as bold lines.
fn heading(line: &str) -> Option<String> {
    let text = line.trim_start().trim_start_matches('#');
    let level = line.trim_start().len() - text.len();
    if !(1..=6).contains(&level) || !text.starts_with([' ', '\t']) {
        return None;
    }
    let mut text = text.trim();
    let bare = text.trim_end_matches('#');
    if bare.ends_with(' ') {
        text = bare.trim_end()
    }
    let text = inline(text);
    Some(if text.contains('`') && text.contains("**") {
        text
    } else {
        format!("**{}**", text.replace("**", ""))
    })
}
/// Left-align table columns that do not ask for anything else.
fn columns(line: &str) -> Option<String> {
    let rule = line.contains('|')
        && line.contains("--")
        && line
            .chars()
            .all(|c| matches!(c, '|' | '-' | ':' | ' ' | '\t'));
    rule.then(|| {
        line.split('|')
            .map(|cell| {
                if cell.contains('-') && !cell.contains(':') {
                    cell.replacen('-', ":-", 1)
                } else {
                    cell.into()
                }
            })
            .collect::<Vec<String>>()
            .join("|")
    })
}
/// The first row of a table, with each cell in bold.
fn header(line: &str) -> String {
    let line = inline(line);
    let mut cells = vec![String::new()];
    let mut escaped = false;
    for c in line.chars() {
        if c == '|' && !escaped {
            cells.push(String::new())
        } else {
            cells.last_mut().unwrap().push(c)
        }
        escaped = c == '\\' && !escaped
    }
    let bold = |cell: &String| {
        let text = cell.trim();
        // Stars inside code are part of the code.
        if text.is_empty() || (text.contains('`') && text.contains("**")) {
            return cell.clone();
        }
        cell.replacen(text, &format!("**{}**", text.replace("**", "")), 1)
    };
    cells.iter().map(bold).collect::<Vec<_>>().join("|")
}
/// Around the bold parts of a heading. Never part of an answer or a title.
const BOLD: [char; 2] = ['\u{2}', '\u{3}'];
/// The heading as plain text, for messages without formatting.
pub fn plain(text: &str) -> String {
    text.replace(BOLD, "")
}
/// Heading of a finished task or turn, followed by what `by` answered:
/// ✅ **title** / 📁 folder / ⭐️ **Claude Code** · Opus 5.6：
pub fn report(
    state: (&str, &str),
    title: &str,
    folder: &str,
    by: (&str, &str, &str),
    text: &str,
) -> String {
    let [on, off] = BOLD;
    let tidy = |s: &str| plain(s).split_whitespace().collect::<Vec<_>>().join(" ");
    let mut out = format!(
        "{} {on}{}{off}{}\n📁 {}\n\n",
        state.0,
        tidy(title),
        state.1,
        tidy(folder)
    );
    if !by.1.is_empty() {
        let gap = if by.2.is_empty() { "" } else { " · " };
        out += &format!("{} {on}{}{off}{gap}{}：\n", by.0, by.1, tidy(by.2))
    }
    out + &clean(&plain(text))
}
/// Leave out marks that only mean something to the Codex app, such as
/// `:codex-annotation{…}` or `::browser-complete{…}`. Code stays as it is.
fn clean(text: &str) -> String {
    static LINE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^\s*(?::{1,3}[a-z][\w-]*(?:\[[^\]]*\])?\{.*\}\s*)+$").unwrap()
    });
    // A code span is matched first, and kept.
    static INSIDE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(`+[^`\n]*`+)|:{1,3}codex-[\w-]+\{[^}\n]*\}|\x{e200}([^\x{e201}\n]*)\x{e201}")
            .unwrap()
    });
    let mut out = String::new();
    let mut state = Fence::default();
    for line in text.split_inclusive('\n') {
        if state.feed(line) {
            out += line
        } else if !LINE.is_match(line) {
            out += &INSIDE.replace_all(line, |c: &Captures| {
                let shown = c
                    .get(2)
                    .is_some_and(|m| m.as_str().starts_with("visualize"));
                match c.get(1) {
                    Some(code) => code.as_str().to_string(),
                    None if shown => "🖼 互動內容請在電腦上查看".into(),
                    None => String::new(),
                }
            })
        } else if out.ends_with("\n\n") {
            // The empty line that follows takes its place.
            out.pop();
        }
    }
    out
}
fn marked(line: &str) -> String {
    line.split(BOLD)
        .enumerate()
        .map(|(n, part)| match n % 2 {
            1 if !part.is_empty() => format!("**{}**", literal(part)),
            _ => literal(part),
        })
        .collect()
}
/// Lists, tables, quotes and code only start after an empty line.
fn block(line: &str) -> bool {
    let line = line.trim_start();
    let digits = line.trim_start_matches(|c: char| c.is_ascii_digit());
    line.starts_with(['|', '>', '#'])
        || ["- ", "* ", "+ ", "---", "***", "```", "~~~"]
            .iter()
            .any(|p| line.starts_with(p))
        || (digits.len() < line.len() && digits.starts_with(['.', ')']))
}
/// Stored message (plain heading, then Markdown) to Rich Markdown.
pub fn markdown(message: &str) -> String {
    let (mut head, mut body) = message.split_once('\n').unwrap_or((message, ""));
    let mut out = String::new();
    if head.contains(BOLD) {
        // Two spaces at the end of a line keep the line break.
        (head, body) = message.split_once("\n\n").unwrap_or((message, ""));
        out += &head.lines().map(marked).collect::<Vec<_>>().join("  \n");
        // Telegram shows no gap between paragraphs, and drops lines of spaces. This
        // sign is blank but not a space.
        out += "  \n\u{2800}\n\n";
        let (by, rest) = body.split_once('\n').unwrap_or((body, ""));
        if by.contains(BOLD) {
            body = rest.trim_start_matches('\n');
            out += &marked(by);
            out += if block(body) { "\n\n" } else { "  \n" }
        }
    } else {
        out += &format!("**{}**\n\n", literal(head.trim()))
    }
    let mut state = Fence::default();
    let mut lines = body.trim_start_matches('\n').lines().peekable();
    while let Some(line) = lines.next() {
        if state.feed(line) {
            out += line
        } else if let Some(title) = heading(line) {
            if !out.ends_with("\n\n") {
                out.push('\n')
            }
            out += &title;
            out.push('\n')
        } else if let Some(rule) = columns(line) {
            out += &rule
        } else if line.contains('|') && lines.peek().is_some_and(|l| columns(l).is_some()) {
            out += &header(line)
        } else {
            // Dashes directly below text would turn that text into a heading.
            let dashes = line.trim();
            if dashes.len() >= 3 && dashes.chars().all(|c| c == '-') && !out.ends_with("\n\n") {
                out.push('\n')
            }
            out += &inline(line)
        }
        out.push('\n')
    }
    if let Some(close) = state.close() {
        out += &close
    }
    out.trim_end().into()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn keeps_markdown_and_neutralises_extras() {
        let body = |s: &str| {
            markdown(&format!("T\n\n{s}"))
                .strip_prefix("**T**\n\n")
                .unwrap()
                .to_string()
        };
        for same in [
            "- **粗體** `Vec<T>`\n- [x] 完成",
            "| **a** | **b** |\n| :-- | --: |\n| 1 || 2 |",
            "```rust\nlet a: Vec<T> = \"![x](y) $5 || ==\";\n```",
            "[文件](https://example.com/a_(b))",
            "> 引用\n\n``a ` <b>``",
            "$x^2$",
        ] {
            assert_eq!(body(same), same);
        }
        assert_eq!(body("Vec<T> 要 $5 到 $10"), "Vec&lt;T> 要 \\$5 到 \\$10");
        assert_eq!(body("[main.rs:3](src/main.rs:3)"), "main.rs:3");
        assert_eq!(body("![圖](https://x.y/a.png)"), "[圖](https://x.y/a.png)");
        assert_eq!(body("![圖](/tmp/a.png)"), "🖼 圖");
        assert_eq!(body("a || b == c"), "a \\|\\| b \\=\\= c");
        assert_eq!(
            body("字\n## 一、**重點** ##\n- a"),
            "字\n\n**一、重點**\n\n- a"
        );
        assert_eq!(body("# `a` 說明"), "**`a` 說明**");
        assert_eq!(body("#標籤"), "#標籤");
        assert_eq!(body("```sh\n# 註解\n```"), "```sh\n# 註解\n```");
        assert_eq!(body("字\n---\n下"), "字\n\n---\n下");
        assert_eq!(
            body("| a | b |\n|---|--:|\n| 1 | 2 |"),
            "| **a** | **b** |\n|:---|--:|\n| 1 | 2 |"
        );
        // Only the first row, whatever it holds.
        assert_eq!(
            body("|  | `x` | 甲**乙** | c\\|d |\n|--|--|--|--|\n| 1 | 2 | 3 | 4 |"),
            "|  | **`x`** | **甲乙** | **c\\|d** |\n|:--|:--|:--|:--|\n| 1 | 2 | 3 | 4 |"
        );
        assert_eq!(body("a | b\n--|--\n1 | 2"), "**a** | **b**\n:--|:--\n1 | 2");
        let code = "```\n| a | b |\n|---|---|\n```";
        assert_eq!(body(code), code);
        // Unfinished syntax must not panic or lose text.
        for odd in ["[a", "[a](b", "`a", "!", "\\", "[中](", "<"] {
            assert!(!body(odd).is_empty(), "{odd}");
        }
        assert_eq!(body("```\nopen"), "```\nopen\n```");
        assert_eq!(markdown("a_b *c* <d>"), "**a\\_b \\*c\\* &lt;d>**");
    }
    #[test]
    fn long_answers_split_cleanly() {
        let code = format!("```py\n{}```\n", "print(1)\n".repeat(600));
        let out = chunks(&code);
        assert!(out.len() > 1);
        for part in &out {
            assert!(part.starts_with("```py\n") && part.trim_end().ends_with("```"));
        }
        let plain = "🍏中".repeat(9000);
        assert_eq!(chunks(&plain).concat(), plain);
        let paragraphs = "一段文字。\n\n".repeat(400);
        assert_eq!(chunks(&paragraphs).concat(), paragraphs);
        assert!(chunks(&paragraphs)
            .iter()
            .all(|c| c.lines().count() <= LINES));
        assert_eq!(chunks(""), vec![""]);
        assert_eq!(clip("短", 100), "短");
        let nearly = format!("{}\n\n尾", "字".repeat(90));
        assert_eq!(clip(&nearly, 100), nearly);
        assert!(clip(&code, 200).ends_with("```\n\n…"));
    }
}
