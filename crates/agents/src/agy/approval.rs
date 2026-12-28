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
const LOCAL_PROGRAMS: [&str; 23] = [
    "ls", "cat", "head", "tail", "grep", "rg", "wc", "sort", "diff", "pwd", "which", "echo",
    "stat", "file", "tree", "basename", "dirname", "true", "cut", "tr", "jq", "realpath",
    "readlink",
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
const SAFE_GIT_CONFIG_KEYS: [&str; 5] = [
    "color.ui",
    "core.quotepath",
    "core.abbrev",
    "log.date",
    "diff.algorithm",
];
const PYTHON_SCRIPTS: [&str; 4] = [
    "packages/lint/scan.py",
    "loop/affected.py",
    "tools/path-case/guard.py",
    "tools/file-size/guard.py",
];
const SAFE_NODE_SCRIPTS: [&str; 7] = [
    "typecheck",
    "lint",
    "lint:styles",
    "lint:cycles",
    "slop",
    "test",
    "test:support",
];
const SAFE_NODE_TOOLS: [&str; 6] = ["vitest", "tsc", "oxlint", "stylelint", "fallow", "ast-grep"];

const PYTHON_LISTINGS: [&str; 2] = [
    "importsubprocess;print(subprocess.run(['git','worktree','list'],capture_output=True,text=True).stdout)",
    "importsubprocess;print(subprocess.run(['git','branch'],capture_output=True,text=True).stdout)",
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

fn allowed_roots<'a>(rules: &'a Rules, cwd: &'a Path) -> Vec<&'a Path> {
    std::iter::once(cwd)
        .chain(rules.dirs.iter().map(PathBuf::as_path))
        .collect()
}

fn resolve_within(allowed_roots: &[&Path], cwd: Option<&Path>, path: &str) -> Option<PathBuf> {
    if path.is_empty() || path.starts_with('~') || path.contains('$') {
        return None;
    }
    let parsed = Path::new(path);
    if parsed.components().any(|part| part == Component::ParentDir) {
        return None;
    }
    let resolved = if parsed.is_relative() {
        cwd?.join(parsed)
    } else {
        parsed.to_path_buf()
    };
    allowed_roots
        .iter()
        .any(|root| resolved.starts_with(root))
        .then_some(resolved)
}

fn within(rules: &Rules, cwd: &Path, path: &str) -> bool {
    let roots = allowed_roots(rules, cwd);
    resolve_within(&roots, Some(cwd), path).is_some()
}

fn within_opt(allowed_roots: &[&Path], cwd: Option<&Path>, path: &str) -> bool {
    resolve_within(allowed_roots, cwd, path).is_some()
}

struct Segment {
    text: String,
    unsafe_redirect: bool,
    persists_cwd: bool,
}

fn shell(rules: &Rules, cwd: &Path, command: &str) -> Tier {
    if secret(command) {
        return Tier::Hard;
    }
    let Some(segments) = segments(command) else {
        return Tier::Outward;
    };
    let roots = allowed_roots(rules, cwd);
    let mut current_cwd = Some(cwd.to_path_buf());
    let mut tier = Tier::Auto;
    for segment in segments {
        let Some(words) = shlex::split(segment.text.trim()) else {
            return Tier::Outward;
        };
        if words.is_empty() {
            continue;
        }
        let result = segment_tier(
            rules,
            &roots,
            &mut current_cwd,
            segment.persists_cwd,
            &words,
        );
        match result {
            Tier::Hard => return Tier::Hard,
            Tier::Outward => tier = Tier::Outward,
            Tier::Auto if segment.unsafe_redirect => tier = Tier::Outward,
            Tier::Auto => {}
        }
    }
    tier
}

fn segments(command: &str) -> Option<Vec<Segment>> {
    let mut parts: Vec<Segment> = Vec::new();
    let mut current = String::new();
    let mut unsafe_redirect = false;
    let mut quote: Option<char> = None;
    let mut i = 0;
    while i < command.len() {
        let rest = &command[i..];
        let c = rest.chars().next()?;
        if quote != Some('\'') && (c == '`' || (c == '$' && rest.starts_with("$("))) {
            return None;
        }
        if quote.is_none()
            && (current.is_empty() || current.ends_with(|ch: char| ch.is_ascii_whitespace()))
            && let Some(len) = match_safe_redirect(rest)
        {
            i += len;
            continue;
        }
        match (quote, c) {
            (None, '\'') | (None, '"') => quote = Some(c),
            (Some(open), _) if open == c => quote = None,
            (None, '>') => {
                unsafe_redirect = true;
                current.push(c);
                i += c.len_utf8();
                continue;
            }
            (None, '&') if rest.starts_with("&&") => {
                parts.push(Segment {
                    text: std::mem::take(&mut current),
                    unsafe_redirect,
                    persists_cwd: true,
                });
                unsafe_redirect = false;
                i += 2;
                continue;
            }
            (None, '|') if rest.starts_with("||") => {
                parts.push(Segment {
                    text: std::mem::take(&mut current),
                    unsafe_redirect,
                    persists_cwd: false,
                });
                unsafe_redirect = false;
                i += 2;
                continue;
            }
            (None, '\n' | ';' | '|' | '&') => {
                parts.push(Segment {
                    text: std::mem::take(&mut current),
                    unsafe_redirect,
                    persists_cwd: matches!(c, '\n' | ';'),
                });
                unsafe_redirect = false;
                i += c.len_utf8();
                continue;
            }
            _ => {}
        }
        current.push(c);
        i += c.len_utf8();
    }
    parts.push(Segment {
        text: current,
        unsafe_redirect,
        persists_cwd: true,
    });
    Some(parts)
}

fn match_safe_redirect(rest: &str) -> Option<usize> {
    const EXACT: [&str; 4] = ["2>&1", "1>&2", ">&2", ">&1"];
    for token in EXACT {
        if let Some(after) = rest.strip_prefix(token)
            && ends_redirect(after)
        {
            return Some(token.len());
        }
    }
    for prefix in ["2>", "1>", "&>", ">"] {
        if let Some(after) = rest.strip_prefix(prefix) {
            let trimmed = after.trim_start_matches([' ', '\t']);
            let ws = after.len() - trimmed.len();
            if let Some(tail) = trimmed.strip_prefix("/dev/null")
                && ends_redirect(tail)
            {
                return Some(prefix.len() + ws + "/dev/null".len());
            }
        }
    }
    None
}

fn ends_redirect(after: &str) -> bool {
    after
        .chars()
        .next()
        .is_none_or(|c| c.is_ascii_whitespace() || matches!(c, ';' | '|' | '&'))
}

fn segment_tier(
    rules: &Rules,
    allowed_roots: &[&Path],
    current_cwd: &mut Option<PathBuf>,
    persists_cwd: bool,
    words: &[String],
) -> Tier {
    let Some(program) = words.first() else {
        return Tier::Auto;
    };
    let rest: Vec<&str> = words.iter().skip(1).map(String::as_str).collect();
    let has = |flag: &str| rest.contains(&flag);
    let cwd = current_cwd.as_deref();
    match program.as_str() {
        "cd" => {
            let next = match rest.as_slice() {
                [target] if *target != "-" => resolve_within(allowed_roots, cwd, target),
                _ => None,
            };
            if persists_cwd || next.is_none() {
                *current_cwd = next.clone();
            }
            if next.is_some() {
                Tier::Auto
            } else {
                Tier::Outward
            }
        }
        "rm" => {
            let outside = rest
                .iter()
                .filter(|arg| !arg.starts_with('-'))
                .any(|path| !within_opt(allowed_roots, cwd, path));
            if outside { Tier::Hard } else { Tier::Outward }
        }
        "git" => git(rules, allowed_roots, cwd, &rest),
        "gh" => github(rules, &rest),
        "cargo" if rest.first().is_some_and(|sub| CARGO_LOCAL.contains(sub)) => Tier::Auto,
        "just" => just(allowed_roots, cwd, &rest),
        "python3" | "python" => python(allowed_roots, cwd, &rest),
        "pnpm" => pnpm(allowed_roots, cwd, &rest),
        "npm" => npm(&rest),
        "npx" => npx(&rest),
        "find" if !(has("-delete") || has("-exec")) => Tier::Auto,
        "uniq" => uniq(&rest),
        "sed" => sed(&rest),
        "mkdir" => file_args_within(
            allowed_roots,
            cwd,
            &rest,
            1,
            "pv",
            &["--parents", "--verbose"],
        ),
        "touch" => file_args_within(allowed_roots, cwd, &rest, 1, "cam", &["--no-create"]),
        "cp" => file_args_within(
            allowed_roots,
            cwd,
            &rest,
            2,
            "rRpfnva",
            &["--recursive", "--no-clobber", "--force", "--verbose"],
        ),
        "mv" => file_args_within(
            allowed_roots,
            cwd,
            &rest,
            2,
            "fnv",
            &["--force", "--no-clobber", "--verbose"],
        ),
        program if LOCAL_PROGRAMS.contains(&program) => Tier::Auto,
        _ => Tier::Outward,
    }
}

fn just(allowed_roots: &[&Path], cwd: Option<&Path>, rest: &[&str]) -> Tier {
    if rest.iter().any(|arg| arg.contains(['`', '$'])) {
        return Tier::Outward;
    }
    let mut i = 0;
    let mut seen_recipe = false;
    while let Some(&arg) = rest.get(i) {
        if !seen_recipe && arg.starts_with('-') {
            match arg {
                "-f" | "--justfile" | "-d" | "--working-directory" => {
                    let Some(&path) = rest.get(i + 1) else {
                        return Tier::Outward;
                    };
                    if !within_opt(allowed_roots, cwd, path) {
                        return Tier::Outward;
                    }
                    i += 2;
                }
                arg if arg.starts_with("--justfile=") => {
                    if !within_opt(allowed_roots, cwd, &arg["--justfile=".len()..]) {
                        return Tier::Outward;
                    }
                    i += 1;
                }
                arg if arg.starts_with("--working-directory=") => {
                    if !within_opt(allowed_roots, cwd, &arg["--working-directory=".len()..]) {
                        return Tier::Outward;
                    }
                    i += 1;
                }
                arg if (arg.starts_with("-f") || arg.starts_with("-d")) && arg.len() > 2 => {
                    if !within_opt(allowed_roots, cwd, &arg[2..]) {
                        return Tier::Outward;
                    }
                    i += 1;
                }
                "-l" | "--list" | "-s" | "--show" | "--summary" | "-n" | "--dry-run" | "-q"
                | "--quiet" | "-u" | "--unsorted" | "--color" => i += 1,
                _ => return Tier::Outward,
            }
            continue;
        }
        seen_recipe = true;
        if arg.contains('/') && !within_opt(allowed_roots, cwd, arg) {
            return Tier::Outward;
        }
        i += 1;
    }
    Tier::Auto
}

fn pnpm(allowed_roots: &[&Path], cwd: Option<&Path>, rest: &[&str]) -> Tier {
    if rest.iter().any(|arg| arg.contains(['`', '$'])) {
        return Tier::Outward;
    }
    let mut i = 0;
    while let Some(&arg) = rest.get(i) {
        match arg {
            "--filter" | "-F" => {
                let Some(&filter) = rest.get(i + 1) else {
                    return Tier::Outward;
                };
                if !within_opt(allowed_roots, cwd, filter) {
                    return Tier::Outward;
                }
                i += 2;
            }
            arg if arg.starts_with("--filter=") => {
                if !within_opt(allowed_roots, cwd, &arg["--filter=".len()..]) {
                    return Tier::Outward;
                }
                i += 1;
            }
            "-r" | "--recursive" | "--if-present" => i += 1,
            _ => break,
        }
    }
    match rest.get(i..) {
        Some([script, ..]) if SAFE_NODE_SCRIPTS.contains(script) => Tier::Auto,
        Some(["run", script, ..]) if SAFE_NODE_SCRIPTS.contains(script) => Tier::Auto,
        Some(["exec", tool, ..]) if SAFE_NODE_TOOLS.contains(tool) => Tier::Auto,
        _ => Tier::Outward,
    }
}

fn npm(rest: &[&str]) -> Tier {
    if rest.iter().any(|arg| arg.contains(['`', '$'])) {
        return Tier::Outward;
    }
    match rest {
        ["test", ..] => Tier::Auto,
        ["run", script, ..] if SAFE_NODE_SCRIPTS.contains(script) => Tier::Auto,
        _ => Tier::Outward,
    }
}

fn npx(rest: &[&str]) -> Tier {
    if rest.iter().any(|arg| arg.contains(['`', '$'])) {
        return Tier::Outward;
    }
    match rest {
        ["--no-install" | "--no", tool, ..] if SAFE_NODE_TOOLS.contains(tool) => Tier::Auto,
        _ => Tier::Outward,
    }
}

fn uniq(rest: &[&str]) -> Tier {
    let mut paths = 0usize;
    let mut after_dashdash = false;
    for arg in rest {
        if !after_dashdash && *arg == "--" {
            after_dashdash = true;
            continue;
        }
        if !after_dashdash && arg.starts_with('-') {
            continue;
        }
        paths += 1;
    }
    if paths <= 1 {
        Tier::Auto
    } else {
        Tier::Outward
    }
}

fn sed(rest: &[&str]) -> Tier {
    match rest {
        ["-n", script, files @ ..]
            if is_sed_print_script(script) && !files.iter().any(|arg| arg.starts_with('-')) =>
        {
            Tier::Auto
        }
        _ => Tier::Outward,
    }
}

fn is_sed_print_script(script: &str) -> bool {
    let Some(range) = script.trim().strip_suffix('p') else {
        return false;
    };
    !range.is_empty()
        && range
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b',' | b'$'))
}

fn file_args_within(
    allowed_roots: &[&Path],
    cwd: Option<&Path>,
    rest: &[&str],
    min_paths: usize,
    short_flags: &str,
    long_flags: &[&str],
) -> Tier {
    let mut paths = 0usize;
    let mut after_dashdash = false;
    for arg in rest {
        if !after_dashdash && *arg == "--" {
            after_dashdash = true;
            continue;
        }
        if !after_dashdash && arg.starts_with('-') {
            let allowed = if arg.starts_with("--") {
                long_flags.contains(arg)
            } else {
                arg.len() > 1 && arg[1..].chars().all(|c| short_flags.contains(c))
            };
            if !allowed {
                return Tier::Outward;
            }
            continue;
        }
        if !within_opt(allowed_roots, cwd, arg) {
            return Tier::Outward;
        }
        paths += 1;
    }
    if paths >= min_paths {
        Tier::Auto
    } else {
        Tier::Outward
    }
}

fn python(allowed_roots: &[&Path], cwd: Option<&Path>, rest: &[&str]) -> Tier {
    match rest {
        [script, ..] if is_allowed_python_script(allowed_roots, cwd, script) => Tier::Auto,
        ["-c", code] if PYTHON_LISTINGS.contains(&code.replace(' ', "").as_str()) => Tier::Auto,
        _ => Tier::Outward,
    }
}

fn is_allowed_python_script(allowed_roots: &[&Path], cwd: Option<&Path>, script: &str) -> bool {
    let Some(resolved) = resolve_within(allowed_roots, cwd, script) else {
        return false;
    };
    if Path::new(script).is_relative() && PYTHON_SCRIPTS.contains(&script) {
        return true;
    }
    allowed_roots.iter().any(|root| {
        resolved
            .strip_prefix(root)
            .ok()
            .and_then(Path::to_str)
            .is_some_and(|rel| PYTHON_SCRIPTS.contains(&rel))
    })
}

fn safe_git_config(kv: &str) -> bool {
    let Some((key, value)) = kv.split_once('=') else {
        return false;
    };
    let key = key.to_ascii_lowercase();
    SAFE_GIT_CONFIG_KEYS.contains(&key.as_str())
        && !value.is_empty()
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

fn names_main(arg: &str) -> bool {
    arg.rsplit([':', '/'])
        .next()
        .is_some_and(|last| matches!(last, "main" | "master"))
}

fn git(rules: &Rules, allowed_roots: &[&Path], cwd: Option<&Path>, rest: &[&str]) -> Tier {
    let mut git_cwd = cwd.map(Path::to_path_buf);
    let mut unsafe_global = false;
    let mut i = 0;
    while let Some(&arg) = rest.get(i) {
        match arg {
            "-C" => {
                let Some(&dir) = rest.get(i + 1) else {
                    return Tier::Outward;
                };
                match resolve_within(allowed_roots, git_cwd.as_deref(), dir) {
                    Some(next) => git_cwd = Some(next),
                    None => {
                        git_cwd = None;
                        unsafe_global = true;
                    }
                }
                i += 2;
            }
            arg if arg.starts_with("-C") && arg.len() > 2 => {
                match resolve_within(allowed_roots, git_cwd.as_deref(), &arg[2..]) {
                    Some(next) => git_cwd = Some(next),
                    None => {
                        git_cwd = None;
                        unsafe_global = true;
                    }
                }
                i += 1;
            }
            "-c" => {
                let Some(&kv) = rest.get(i + 1) else {
                    return Tier::Outward;
                };
                if !safe_git_config(kv) {
                    unsafe_global = true;
                }
                i += 2;
            }
            arg if arg.starts_with("-c") && arg.len() > 2 => {
                if !safe_git_config(&arg[2..]) {
                    unsafe_global = true;
                }
                i += 1;
            }
            "--no-pager" | "--no-optional-locks" => i += 1,
            _ => break,
        }
    }
    let (sub, args) = match rest.get(i..).and_then(|tail| tail.split_first()) {
        Some((sub, args)) => (*sub, args),
        None => return Tier::Outward,
    };
    let forced = args.iter().any(|arg| {
        matches!(*arg, "-f" | "--force" | "--delete" | "-d")
            || arg.starts_with("--force")
            || arg.starts_with('+')
    });
    let main = args.iter().any(|arg| names_main(arg));
    let tier = match sub {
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
    };
    match tier {
        Tier::Auto if unsafe_global => Tier::Outward,
        other => other,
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
