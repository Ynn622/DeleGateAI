//! Which actions deserve a second look. Used to mark requests on the phone, and to keep
//! asking in conversations that may otherwise go ahead by themselves.
//!
//! This reads commands like a careful person would, not like a shell. It cannot see what a
//! script does, so it is a reminder and no protection. When in doubt, it speaks up.
use std::path::{Component, Path, PathBuf};

const DELETE: &str = "會刪除檔案";
const UNCLEAR: &str = "看不出實際會執行什麼";
const PRIVATE: &str = "會碰到敏感的設定或金鑰";
const ONLINE: &str = "會改動線上的資料";
const OUTSIDE: &str = "會修改專案外的檔案";
const SYSTEM: &str = "會改動系統或其他程式";
/// Longer commands are not read at all.
const MOST: usize = 50_000;

/// Words of each simple command, and whether its input comes from the one before.
type Part = (Vec<String>, bool);

/// Split a script into simple commands. Quotes and backslashes are resolved, so that
/// `r\m` and `"rm"` are found as well. None if the quotes do not match.
fn split(script: &str) -> Option<Vec<Part>> {
    let (mut parts, mut words, mut word) = (vec![], vec![], String::new());
    let (mut quoted, mut piped) = (false, false);
    let mut chars = script.chars().peekable();
    macro_rules! word {
        () => {
            if quoted || !word.is_empty() {
                words.push(std::mem::take(&mut word))
            }
            quoted = false;
        };
    }
    macro_rules! part {
        ($next:expr) => {
            word!();
            if !words.is_empty() {
                parts.push((std::mem::take(&mut words), piped))
            }
            piped = $next;
        };
    }
    while let Some(c) = chars.next() {
        match c {
            '\'' => {
                quoted = true;
                loop {
                    match chars.next()? {
                        '\'' => break,
                        c => word.push(c),
                    }
                }
            }
            '"' => {
                quoted = true;
                loop {
                    match chars.next()? {
                        '"' => break,
                        '\\' => word.push(chars.next()?),
                        c => word.push(c),
                    }
                }
            }
            '\\' => match chars.next() {
                Some('\n') | None => {}
                Some(c) => word.push(c),
            },
            '#' if word.is_empty() && !quoted => {
                while chars.peek().is_some_and(|c| *c != '\n') {
                    chars.next();
                }
            }
            // `2>&1` and `&>` are no new command.
            '&' if word.ends_with(['>', '<']) || chars.peek() == Some(&'>') => word.push(c),
            '|' => {
                let or = chars.next_if_eq(&'|').is_some();
                chars.next_if_eq(&'&');
                part!(!or);
            }
            ';' | '&' | '\n' | '(' | ')' | '`' => {
                part!(false);
            }
            c if c.is_whitespace() => {
                word!();
            }
            c => word.push(c),
        }
    }
    part!(false);
    let _ = (piped, quoted);
    Some(parts)
}
fn name(word: &str) -> &str {
    word.rsplit('/').next().unwrap_or(word)
}
fn private(text: &str) -> bool {
    let text = text.to_lowercase();
    [
        ".ssh",
        ".aws",
        ".gnupg",
        ".netrc",
        "id_rsa",
        "id_ed25519",
        ".zshrc",
        ".zshenv",
        ".zprofile",
        ".bashrc",
        ".bash_profile",
        ".profile",
        ".gitconfig",
        ".git/hooks",
        ".git/config",
        ".claude/",
        ".codex/",
        "launchagents",
        "launchdaemons",
        "keychain",
        "/etc/",
        "/dev/disk",
        "/dev/rdisk",
        "/dev/sd",
        "/dev/nvme",
        "systemd/user",
    ]
    .iter()
    .any(|p| text.contains(p))
        || text
            .split(|c: char| c.is_whitespace() || "/='\"<>:@".contains(c))
            .any(|w| w == ".env" || (w.starts_with(".env.") && !w.ends_with("example")))
}
/// What is worth knowing about a shell command before it runs.
pub fn command(script: &str) -> Option<&'static str> {
    if script.len() > MOST {
        return Some(UNCLEAR);
    }
    look(script, 0).or_else(|| private(script).then_some(PRIVATE))
}
fn look(script: &str, depth: u8) -> Option<&'static str> {
    if depth > 4 {
        return Some(UNCLEAR);
    }
    let parts = split(script);
    if parts.is_none() || script.contains("<<") {
        // Quotes in a heredoc are mere text and need not match, so read line by line too.
        let found = script.lines().find_map(|l| {
            split(l)
                .unwrap_or_else(|| split(&l.replace(['\'', '"'], " ")).unwrap_or_default())
                .iter()
                .find_map(|p| simple(p, script, depth))
        });
        if found.is_some() || !script.contains("<<") {
            return found.or(Some(UNCLEAR));
        }
    }
    let parts = parts.unwrap_or_default();
    // Substitutions also work inside double quotes, which `split` keeps together.
    let inner = script.match_indices("$(").map(|(at, _)| &script[at + 2..]);
    let ticks = script.split('`').skip(1).step_by(2);
    parts
        .iter()
        .find_map(|p| simple(p, script, depth))
        .or_else(|| {
            inner
                .chain(ticks)
                .filter_map(|s| split(s.split([')', '"']).next().unwrap_or(s)))
                .flatten()
                .find_map(|p| simple(&p, script, depth + 1))
        })
}
fn simple((words, piped): &Part, script: &str, depth: u8) -> Option<&'static str> {
    // What only leads to the real command.
    let lead = |w: &str| {
        let variable = w.split_once('=').is_some_and(|(k, _)| {
            !k.is_empty() && k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        });
        variable
            || matches!(
                name(w),
                "do" | "then"
                    | "else"
                    | "elif"
                    | "if"
                    | "while"
                    | "until"
                    | "!"
                    | "{"
                    | "}"
                    | "time"
                    | "env"
                    | "nohup"
                    | "exec"
                    | "command"
                    | "builtin"
                    | "nice"
                    | "caffeinate"
                    | "stdbuf"
                    | "timeout"
                    | "gtimeout"
            )
    };
    let mut at = 0;
    while let Some(w) = words.get(at) {
        // `timeout 30`, `env -i`, `nice -n 5`
        let detail = at > 0 && (w.starts_with('-') || w.starts_with(|c: char| c.is_ascii_digit()));
        if !lead(w) && !detail {
            break;
        }
        at += 1
    }
    let first = words.get(at)?;
    let args: Vec<&str> = words[at + 1..].iter().map(String::as_str).collect();
    let has = |list: &[&str]| args.iter().any(|a| list.contains(a));
    // Short options may be joined, as in `-rf`.
    let flag = |c: char| {
        args.iter()
            .any(|a| a.starts_with('-') && !a.starts_with("--") && a.contains(c))
    };
    let sub: Vec<&str> = args
        .iter()
        .filter(|a| !a.starts_with('-'))
        .copied()
        .collect();
    let sub = |n: usize| sub.get(n).copied().unwrap_or_default();
    let verb = |list: &[&str]| list.contains(&sub(0)) || list.contains(&sub(1));
    let rest = |from: usize| args.get(from..).unwrap_or_default().join(" ");
    let code = |words: &[&str]| words.iter().any(|w| script.contains(w));
    // Many programs pass a command on, such as `remote 'rm x'` or `box sudo rm x`.
    let passed = || {
        args.iter()
            .enumerate()
            .find_map(|(n, a)| match name(a) {
                "sudo" | "bash" | "sh" | "zsh" => look(&rest(n), depth + 1),
                _ if a.contains(char::is_whitespace) => look(a, depth + 1),
                _ => None,
            })
            .filter(|found| *found != UNCLEAR)
    };
    // `$DIR/python` still tells what runs, `$TOOL` does not.
    if first.starts_with(['$', '/']) && name(first).contains('$') {
        return Some(UNCLEAR);
    }
    match name(first).to_lowercase().as_str() {
        "sudo" | "doas" | "su" => Some("會用管理員權限執行"),
        "rm" | "rmdir" | "unlink" | "shred" | "srm" | "trash" | "truncate" => Some(DELETE),
        "find" | "fd" => {
            if has(&["-delete"]) {
                return Some(DELETE);
            }
            let run = ["-exec", "-execdir", "-ok", "-okdir", "-x", "-X", "--exec"];
            let at = args.iter().position(|a| run.contains(a))?;
            look(&rest(at + 1), depth + 1)
        }
        "xargs" | "parallel" => (0..args.len().min(6))
            .filter(|n| !args[*n].starts_with('-'))
            .find_map(|n| look(&rest(n), depth + 1)),
        "dd" | "fdisk" | "diskutil" | "wipefs" | "parted" => Some("會改動磁碟"),
        n if n.starts_with("mkfs") || n.starts_with("newfs") => Some("會改動磁碟"),
        "git" => git(&args),
        "sh" | "bash" | "zsh" | "dash" | "fish" | "ksh" => {
            let inline = args
                .iter()
                .position(|a| a.starts_with('-') && !a.starts_with("--") && a.ends_with('c'));
            match inline {
                Some(at) => args.get(at + 1).and_then(|s| look(s, depth + 1)),
                // `curl … | sh`
                None => (*piped && sub(0).is_empty() || has(&["-s"])).then_some(UNCLEAR),
            }
        }
        "eval" => look(&rest(0), depth + 1),
        "ssh" => Some("會連到其他電腦"),
        "scp" | "sftp" | "nc" | "ncat" => Some("會把資料傳出去"),
        "rsync"
            if args
                .iter()
                .any(|a| a.starts_with("--del") || *a == "--remove-source-files") =>
        {
            Some(DELETE)
        }
        "rsync" if args.iter().any(|a| !a.starts_with('-') && a.contains(':')) => {
            Some("會把資料傳出去")
        }
        "curl" | "wget" => {
            let sends = flag('d') && name(first) == "curl"
                || flag('F')
                || flag('T')
                || flag('X')
                || args.iter().any(|a| {
                    [
                        "--data",
                        "--form",
                        "--upload-file",
                        "--request",
                        "--json",
                        "--post",
                        "--method",
                    ]
                    .iter()
                    .any(|o| a.starts_with(o))
                });
            sends.then_some("會把資料傳出去")
        }
        n if n.starts_with("python")
            || ["node", "ruby", "perl", "deno", "bun", "php"].contains(&n) =>
        {
            if *piped && args.is_empty() {
                return Some(UNCLEAR);
            }
            if code(&[
                "rmtree",
                "os.remove",
                "os.unlink",
                ".unlink(",
                "os.rmdir",
                ".rmdir(",
                "rmSync",
                "unlinkSync",
                "rimraf",
                "rm_rf",
                "FileUtils.rm",
                "File.delete",
                "send2trash",
            ]) {
                return Some(DELETE);
            }
            code(&[
                "subprocess",
                "os.system",
                "os.popen",
                "child_process",
                "exec(",
            ])
            .then_some(UNCLEAR)
        }
        "gh" | "glab" => {
            let acts = [
                "create", "delete", "merge", "close", "edit", "comment", "review", "upload", "run",
                "set", "remove", "rename", "archive", "sync", "reopen", "ready", "fork",
                "transfer",
            ];
            let api = sub(0) == "api"
                && (flag('X')
                    || flag('f')
                    || flag('F')
                    || has(&["--method", "--input", "--field"]));
            (api || acts.contains(&sub(1)) && !has(&["list", "view"])).then_some(ONLINE)
        }
        "npm" | "pnpm" | "yarn" | "cargo" | "twine" | "gem" | "uv" | "poetry"
            if verb(&[
                "publish",
                "unpublish",
                "upload",
                "push",
                "yank",
                "deprecate",
            ]) =>
        {
            Some("會公開發行")
        }
        "docker" | "podman" | "orb" | "orbctl" => {
            if verb(&["rm", "rmi", "prune", "down", "delete", "reset"]) {
                Some("會刪除容器或資料")
            } else {
                verb(&["push"]).then_some(ONLINE).or_else(passed)
            }
        }
        "kubectl" | "helm" | "terraform" | "tofu" | "pulumi" | "aws" | "gcloud" | "az"
        | "vercel" | "netlify" | "fly" | "heroku" | "wrangler" | "firebase" | "supabase" => {
            Some(ONLINE)
        }
        "sqlite3" | "psql" | "mysql" | "mariadb" | "mongosh" | "redis-cli" | "duckdb" => {
            let text = script.to_lowercase();
            [
                "drop ",
                "delete ",
                "truncate ",
                "update ",
                "alter ",
                "flush",
                "remove",
                "del ",
            ]
            .iter()
            .any(|w| text.contains(w))
            .then_some("會改動資料庫")
        }
        "kill" | "killall" | "pkill" | "launchctl" | "systemctl" | "crontab" | "shutdown"
        | "reboot" | "halt" | "osascript" | "security" | "csrutil" | "spctl" | "tccutil"
        | "networksetup" | "scutil" | "pmset" | "chown" | "chflags" | "loginctl" => Some(SYSTEM),
        "defaults" if verb(&["write", "delete", "import"]) => Some(SYSTEM),
        "chmod" if flag('R') || has(&["--recursive", "777"]) => Some(SYSTEM),
        "brew" | "apt" | "apt-get" | "dnf" | "pip" | "pip3"
            if verb(&["uninstall", "remove", "purge", "autoremove", "cleanup"]) =>
        {
            Some(SYSTEM)
        }
        // These only look at or print what they are given.
        "echo" | "printf" | "grep" | "egrep" | "rg" | "ag" | "sed" | "awk" | "jq" | "yq"
        | "test" | "[" | "[[" | "cat" | "head" | "tail" | "ls" | "diff" | "sort" | "cut" | "tr"
        | "magick" | "convert" | "ffmpeg" => None,
        _ => passed(),
    }
}
fn git(args: &[&str]) -> Option<&'static str> {
    const LOSE: &str = "會丟棄 Git 的修改或紀錄";
    let mut at = 0;
    while let Some(a) = args.get(at).filter(|a| a.starts_with('-')) {
        at += if ["-C", "-c", "--git-dir", "--work-tree"].contains(a) {
            2
        } else {
            1
        }
    }
    let rest = args.get(at + 1..).unwrap_or_default();
    let has = |list: &[&str]| rest.iter().any(|a| list.contains(a));
    let short = |c: char| {
        rest.iter()
            .any(|a| a.starts_with('-') && !a.starts_with("--") && a.contains(c))
    };
    match *args.get(at)? {
        "push" => {
            let force = short('f')
                || rest
                    .iter()
                    .any(|a| a.starts_with("--force") || a.starts_with('+'));
            Some(if force {
                "會強制推送，可能蓋掉遠端的紀錄"
            } else if short('d') || has(&["--delete", "--mirror", "--prune"]) {
                "會刪除遠端的分支"
            } else {
                "會推送到遠端"
            })
        }
        "reset" if has(&["--hard", "--merge", "--keep"]) => Some(LOSE),
        "clean" if !short('n') && !has(&["--dry-run"]) => Some(DELETE),
        "rm" if !has(&["--cached"]) => Some(DELETE),
        "checkout" | "switch"
            if short('f') || has(&["--", ".", "--force", "--discard-changes"]) =>
        {
            Some(LOSE)
        }
        "restore" if !has(&["--staged", "-S"]) || has(&["--worktree", "-W"]) => Some(LOSE),
        "branch" | "tag" if short('d') || short('D') || has(&["--delete"]) => Some(LOSE),
        "stash" if has(&["drop", "clear"]) => Some(LOSE),
        "worktree" if has(&["remove", "prune"]) => Some(DELETE),
        "filter-branch" | "filter-repo" | "update-ref" | "gc" => Some(LOSE),
        "reflog" if has(&["expire", "delete"]) => Some(LOSE),
        "config" if has(&["--global", "--system"]) => Some(PRIVATE),
        _ => None,
    }
}
/// The same for files that are written. `removed` are deleted or moved away.
pub fn files<'a>(
    cwd: &Path,
    written: impl IntoIterator<Item = &'a str>,
    removed: bool,
) -> Option<&'static str> {
    if removed {
        return Some(DELETE);
    }
    let real = cwd.canonicalize().ok();
    written.into_iter().find_map(|file| {
        let mut path = PathBuf::new();
        for part in cwd.join(file).components() {
            match part {
                Component::ParentDir => drop(path.pop()),
                Component::CurDir => {}
                part => path.push(part),
            }
        }
        // A link inside the project may lead out of it.
        let linked = path
            .parent()
            .and_then(|p| p.canonicalize().ok())
            .zip(real.as_ref())
            .is_some_and(|(p, real)| !p.starts_with(real));
        match path.strip_prefix(cwd) {
            _ if !cwd.is_absolute() || linked => Some(OUTSIDE),
            Err(_) if private(file) => Some(PRIVATE),
            Err(_) => Some(OUTSIDE),
            // The project itself may be inside a folder with such a name.
            Ok(inside) => private(&format!("{}", inside.display())).then_some(PRIVATE),
        }
    })
}
/// The same for a file that is only read.
pub fn read(file: &str) -> Option<&'static str> {
    private(file).then_some(PRIVATE)
}
/// Files of a patch in the format of Codex, and whether any of them goes away.
pub fn patch(text: &str) -> (Vec<&str>, bool) {
    let mut files = vec![];
    let mut removed = false;
    for line in text.lines() {
        for (mark, gone) in [
            ("*** Add File: ", false),
            ("*** Update File: ", false),
            ("*** Move to: ", false),
            ("*** Delete File: ", true),
        ] {
            if let Some(file) = line.strip_prefix(mark) {
                files.push(file.trim());
                removed |= gone
            }
        }
    }
    (files, removed)
}
