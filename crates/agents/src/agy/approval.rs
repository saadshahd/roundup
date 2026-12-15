use std::path::{Component, Path, PathBuf};

use contracts::agent::Order;
use serde_json::{Value, json};

pub(super) const MATCHER: &str = "*";

const SERVER: &str = "roundup_roundup";
const DOOR_REFUSED: &str = "terminal_write";
const SECRETS: [&str; 10] = [
    ".env",
    ".ssh",
    ".aws",
    ".netrc",
    "id_rsa",
    "id_ed25519",
    "credential",
    "secret",
    "keychain",
    "auth token",
];
const READ_TOOLS: [&str; 6] = [
    "view_file",
    "read_file",
    "list_dir",
    "grep_search",
    "find_by_name",
    "view_file_outline",
];
const EDIT_TOOLS: [&str; 4] = [
    "write_file",
    "edit_file",
    "write_to_file",
    "replace_file_content",
];
const PATH_KEYS: [&str; 7] = [
    "Path",
    "AbsolutePath",
    "TargetFile",
    "SearchPath",
    "SearchDirectory",
    "DirectoryPath",
    "File",
];
const LOCAL_PROGRAMS: [&str; 18] = [
    "ls", "cat", "head", "tail", "grep", "rg", "wc", "sort", "diff", "pwd", "which", "echo",
    "stat", "file", "tree", "basename", "dirname", "true",
];
const CARGO_LOCAL: [&str; 7] = [
    "test", "check", "clippy", "fmt", "nextest", "build", "metadata",
];
const GIT_READ: [&str; 14] = [
    "status",
    "log",
    "diff",
    "show",
    "rev-parse",
    "ls-files",
    "describe",
    "blame",
    "fetch",
    "ls-remote",
    "shortlog",
    "rev-list",
    "cat-file",
    "merge-base",
];
const PYTHON_FORBIDDEN: [&str; 14] = [
    "open(", "write", "unlink", "remove", "rmtree", "rmdir", "system", "popen", "urllib",
    "requests", "socket", "push", "delete", "reset",
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Authority {
    pub pr: bool,
    pub issue: bool,
}

impl Authority {
    pub fn of_order(order: &Order) -> Self {
        let Order::Work {
            title,
            ask,
            done,
            limits,
        } = order
        else {
            return Self::default();
        };
        let named = |texts: &[&str]| {
            let words: Vec<String> = texts
                .iter()
                .flat_map(|text| text.split(|c: char| !c.is_alphanumeric()))
                .map(str::to_lowercase)
                .collect();
            let pull = words.windows(2).any(
                |pair| matches!(pair, [first, second] if first == "pull" && second == "request"),
            );
            let pr = pull
                || words
                    .iter()
                    .any(|word| matches!(word.as_str(), "pr" | "prs" | "push"));
            let issue = words
                .iter()
                .any(|word| matches!(word.as_str(), "issue" | "issues"));
            Self { pr, issue }
        };
        let granted = named(&[
            title.as_deref().unwrap_or_default(),
            ask,
            done.as_deref().unwrap_or_default(),
        ]);
        let limits: Vec<&str> = limits.iter().map(String::as_str).collect();
        let barred = named(&limits);
        Self {
            pr: granted.pr && !barred.pr,
            issue: granted.issue && !barred.issue,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Rules {
    pub door: bool,
    pub mcp: bool,
    pub authority: Authority,
    pub dirs: Vec<PathBuf>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Settlement {
    Allow,
    Approve,
    AskDoor(String),
}

impl Settlement {
    pub fn answer(&self) -> Value {
        match self {
            Self::Approve => json!({"decision": "auto_approve"}),
            Self::Allow | Self::AskDoor(_) => json!({"decision": "allow"}),
        }
    }
}

pub fn deny(reason: &str) -> Value {
    json!({"decision": "deny", "reason": reason})
}

#[derive(PartialEq)]
enum Tier {
    Hard,
    Auto,
    Outward,
}

pub fn decision(rules: &Rules, payload: &Value) -> Settlement {
    let call = payload.get("toolCall");
    let name = text(call.and_then(|call| call.get("name")));
    let args = call.and_then(|call| call.get("args"));
    let cwd = Path::new(text(payload.get("cwd")));
    let (server, tool) = mcp_call(name, args);
    if !server.is_empty() || name.starts_with("mcp_") {
        let approved = rules.mcp && server == SERVER && !(rules.door && tool == DOOR_REFUSED);
        return if approved {
            Settlement::Approve
        } else {
            Settlement::Allow
        };
    }
    let field = |key: &str| text(args.and_then(|args| args.get(key)));
    if name == "run_command" {
        let command = field("CommandLine");
        return match shell(rules, cwd, command) {
            Tier::Hard => Settlement::Allow,
            Tier::Auto => Settlement::Approve,
            Tier::Outward => Settlement::AskDoor(command.to_owned()),
        };
    }
    let read = READ_TOOLS.contains(&name);
    if !read && !EDIT_TOOLS.contains(&name) {
        return Settlement::Allow;
    }
    let paths: Vec<&str> = PATH_KEYS
        .iter()
        .map(|key| field(key))
        .filter(|path| !path.is_empty())
        .collect();
    let secret = paths.iter().any(|path| secret(path));
    let inside = paths.iter().all(|path| within(rules, cwd, path)) && (read || !paths.is_empty());
    if !secret && inside {
        Settlement::Approve
    } else {
        Settlement::Allow
    }
}

fn text(value: Option<&Value>) -> &str {
    value.and_then(Value::as_str).unwrap_or_default()
}

fn mcp_call<'a>(name: &'a str, args: Option<&'a Value>) -> (&'a str, &'a str) {
    if name == "call_mcp_tool" {
        return (
            text(args.and_then(|args| args.get("ServerName"))),
            text(args.and_then(|args| args.get("ToolName"))),
        );
    }
    match name.strip_prefix("mcp_") {
        Some(rest) => rest
            .strip_prefix(SERVER)
            .and_then(|tool| tool.strip_prefix('_'))
            .map_or(("", ""), |tool| (SERVER, tool)),
        None => ("", ""),
    }
}

fn secret(text: &str) -> bool {
    let lower = text.to_lowercase();
    SECRETS.iter().any(|secret| lower.contains(secret))
}

fn within(rules: &Rules, cwd: &Path, path: &str) -> bool {
    if path.starts_with('~') || path.contains('$') {
        return false;
    }
    let path = Path::new(path);
    if path.components().any(|part| part == Component::ParentDir) {
        return false;
    }
    if path.is_relative() {
        return true;
    }
    std::iter::once(cwd)
        .chain(rules.dirs.iter().map(PathBuf::as_path))
        .any(|root| path.starts_with(root))
}

fn shell(rules: &Rules, cwd: &Path, command: &str) -> Tier {
    if secret(command) {
        return Tier::Hard;
    }
    let mut tier = Tier::Auto;
    let Some(segments) = segments(command) else {
        return Tier::Outward;
    };
    for segment in segments {
        let Some(words) = shlex::split(segment.trim()) else {
            return Tier::Outward;
        };
        if words.is_empty() {
            continue;
        }
        match segment_tier(rules, cwd, &words) {
            Tier::Hard => return Tier::Hard,
            Tier::Outward => tier = Tier::Outward,
            Tier::Auto => {}
        }
    }
    tier
}

fn segments(command: &str) -> Option<Vec<String>> {
    let mut parts = vec![String::new()];
    let mut quote: Option<char> = None;
    let mut chars = command.chars().peekable();
    while let Some(c) = chars.next() {
        match (quote, c) {
            (None, '\'') | (None, '"') => quote = Some(c),
            (Some(open), _) if open == c => quote = None,
            (None, '`') => return None,
            (None, '$') if chars.peek() == Some(&'(') => return None,
            (None, '\n' | ';' | '|' | '&') => parts.push(String::new()),
            _ => {}
        }
        if !(quote.is_none() && matches!(c, '\n' | ';' | '|' | '&')) {
            parts.last_mut()?.push(c);
        }
    }
    Some(parts)
}

fn segment_tier(rules: &Rules, cwd: &Path, words: &[String]) -> Tier {
    let Some(program) = words.first() else {
        return Tier::Auto;
    };
    let rest: Vec<&str> = words.iter().skip(1).map(String::as_str).collect();
    let has = |flag: &str| rest.contains(&flag);
    match program.as_str() {
        "rm" => {
            let outside = rest
                .iter()
                .filter(|arg| !arg.starts_with('-'))
                .any(|path| !within(rules, cwd, path));
            if outside { Tier::Hard } else { Tier::Outward }
        }
        "git" => git(rules, &rest),
        "gh" => github(rules, &rest),
        "cargo" if rest.first().is_some_and(|sub| CARGO_LOCAL.contains(sub)) => Tier::Auto,
        "just" if rest.iter().all(|arg| !arg.contains(['/', '`', '$'])) => Tier::Auto,
        "python3" | "python" => python(&rest),
        "find" if !(has("-delete") || has("-exec")) => Tier::Auto,
        program if LOCAL_PROGRAMS.contains(&program) => {
            let redirected = words.iter().any(|word| word.contains('>'));
            if redirected {
                Tier::Outward
            } else {
                Tier::Auto
            }
        }
        _ => Tier::Outward,
    }
}

fn python(rest: &[&str]) -> Tier {
    match rest {
        ["packages/lint/scan.py", ..] => Tier::Auto,
        ["-c", code] => {
            let lower = code.to_lowercase();
            let listing = lower.contains("worktree") || lower.contains("branch");
            if listing && PYTHON_FORBIDDEN.iter().all(|word| !lower.contains(word)) {
                Tier::Auto
            } else {
                Tier::Outward
            }
        }
        _ => Tier::Outward,
    }
}

fn names_main(arg: &str) -> bool {
    arg.rsplit([':', '/'])
        .next()
        .is_some_and(|last| matches!(last, "main" | "master"))
}

fn git(rules: &Rules, rest: &[&str]) -> Tier {
    let (sub, args) = match rest.split_first() {
        Some((sub, args)) => (*sub, args),
        None => return Tier::Outward,
    };
    let forced = args.iter().any(|arg| {
        matches!(*arg, "-f" | "--force" | "--delete" | "-d")
            || arg.starts_with("--force")
            || arg.starts_with('+')
    });
    let main = args.iter().any(|arg| names_main(arg));
    match sub {
        "push" if forced || main => Tier::Hard,
        "push" if rules.authority.pr => Tier::Auto,
        "branch" | "checkout" | "switch" | "reset" | "update-ref" | "merge" | "rebase" if main => {
            Tier::Hard
        }
        "branch"
            if args.iter().all(|arg| {
                !arg.starts_with('-')
                    || matches!(
                        *arg,
                        "-a" | "-r" | "-v" | "-vv" | "--list" | "--show-current"
                    )
            }) =>
        {
            Tier::Auto
        }
        "worktree" if args.first() == Some(&"list") => Tier::Auto,
        "stash" if args.first() == Some(&"list") => Tier::Auto,
        "remote"
            if args
                .iter()
                .all(|arg| matches!(*arg, "-v" | "get-url" | "show") || !arg.starts_with('-')) =>
        {
            Tier::Auto
        }
        "config" if args.contains(&"--get") => Tier::Auto,
        sub if GIT_READ.contains(&sub) => Tier::Auto,
        _ => Tier::Outward,
    }
}

fn github(rules: &Rules, rest: &[&str]) -> Tier {
    let has = |flag: &str| rest.contains(&flag);
    match rest {
        ["pr", "merge", ..] if has("--admin") => Tier::Hard,
        ["pr", "merge", ..] if has("--auto") && rules.authority.pr => Tier::Auto,
        ["pr", "create" | "edit", ..] if rules.authority.pr => Tier::Auto,
        ["issue", "create" | "comment" | "edit", ..] if rules.authority.issue => Tier::Auto,
        [
            "pr" | "issue" | "run" | "repo",
            "view" | "list" | "status" | "checks",
            ..,
        ] => Tier::Auto,
        _ => Tier::Outward,
    }
}
