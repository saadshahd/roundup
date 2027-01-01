use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use contracts::history::{HistoryAsk, HistoryMark, HistoryMarkKind, MAX_HISTORY_TITLE};
use regex::Regex;
use rpc::RpcError;
use serde_json::Value;

use super::Launcher;
use super::conversation::at;
use crate::history::{
    AgentRecord, AskMessage, EngineRead, HistoryQuery, HistoryRecords, HistorySource,
};

const HEAD_LINES: usize = 40;
const LONG_LINE: usize = 256 * 1024;
const PARSE_LINE: usize = 4 * 1024 * 1024;
const FIRST_TEXT: usize = 64 * 1024;
const MAX_WORDS: usize = 20_000;

pub struct ClaudeHistory {
    projects: PathBuf,
}

impl Launcher {
    pub fn history(&self) -> ClaudeHistory {
        ClaudeHistory {
            projects: self.conversation_dir.join("projects"),
        }
    }
}

struct Head {
    path: PathBuf,
    key: String,
    start: i64,
}

pub(crate) enum Line {
    Eof,
    Text(Vec<u8>),
    Huge(Vec<u8>),
}

pub(crate) fn next_line(reader: &mut impl BufRead) -> std::io::Result<Line> {
    let mut kept = Vec::new();
    let mut seen = 0usize;
    loop {
        let chunk = reader.fill_buf()?;
        if chunk.is_empty() {
            return Ok(if seen == 0 {
                Line::Eof
            } else {
                finish(kept, seen)
            });
        }
        let end = chunk.iter().position(|b| *b == b'\n');
        let take = end.unwrap_or(chunk.len());
        let room = PARSE_LINE.saturating_sub(kept.len());
        kept.extend_from_slice(chunk.get(..take.min(room)).unwrap_or_default());
        seen += take;
        reader.consume(end.map_or(take, |i| i + 1));
        if end.is_some() {
            return Ok(finish(kept, seen));
        }
    }
}

fn finish(kept: Vec<u8>, seen: usize) -> Line {
    if seen > PARSE_LINE {
        Line::Huge(kept)
    } else {
        Line::Text(kept)
    }
}

fn millis(record: &Value) -> Option<i64> {
    at(record, "timestamp")
        .as_str()
        .and_then(|text| text.parse::<jiff::Timestamp>().ok())
        .map(|time| time.as_millisecond())
}

fn mangled(path: &Path) -> String {
    path.to_string_lossy()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect()
}

#[cfg(test)]
thread_local! {
    static OPENED: std::cell::RefCell<Vec<(PathBuf, bool)>> = const { std::cell::RefCell::new(Vec::new()) };
}

fn head_of(path: &Path) -> Option<(String, i64, String, bool)> {
    #[cfg(test)]
    OPENED.with(|log| log.borrow_mut().push((path.to_path_buf(), false)));
    let mut reader = BufReader::new(File::open(path).ok()?);
    let (mut cwd, mut start, mut key, mut side) = (None, None, None, false);
    for _ in 0..HEAD_LINES {
        let Line::Text(line) = next_line(&mut reader).ok()? else {
            continue;
        };
        let Ok(record) = serde_json::from_slice::<Value>(&line) else {
            continue;
        };
        side |= *at(&record, "isSidechain") == true;
        cwd = cwd.or_else(|| at(&record, "cwd").as_str().map(str::to_owned));
        start = start.or_else(|| millis(&record));
        key = key.or_else(|| at(&record, "sessionId").as_str().map(str::to_owned));
        if cwd.is_some() && start.is_some() && key.is_some() {
            break;
        }
    }
    Some((cwd?, start?, key?, side))
}

fn stem(path: &Path) -> String {
    path.file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
}

#[derive(Default)]
struct Fold {
    end: i64,
    first: Option<(i64, String)>,
    turns: Vec<(i64, u64)>,
    words: HashSet<String>,
    skills: Vec<(String, i64)>,
    marks: Vec<HistoryMark>,
    custom: Option<String>,
    ai: Option<String>,
    pending: HashMap<String, &'static str>,
    roots: Vec<PathBuf>,
}

pub(crate) fn nobody(record: &Value, text: &str) -> bool {
    let text = text.trim_start();
    *at(record, "isMeta") == true
        || text.is_empty()
        || text.starts_with('<')
        || text.starts_with("Caveat:")
        || text.starts_with("[Request interrupted")
}

pub(crate) fn hash(text: &str) -> u64 {
    text.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3)
    })
}

pub(crate) fn picture() -> Option<&'static Regex> {
    static RE: OnceLock<Option<Regex>> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?i)\.(png|jpe?g|gif|webp)\b").ok())
        .as_ref()
}

pub(crate) fn made() -> Option<&'static Regex> {
    static RE: OnceLock<Option<Regex>> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"/(pull|issues)/(\d+)").ok())
        .as_ref()
}

impl Fold {
    fn mark(&mut self, kind: HistoryMarkKind, at: i64, number: Option<u32>, name: Option<String>) {
        let mark = HistoryMark {
            kind,
            at,
            number,
            name,
        };
        if !self.marks.contains(&mark) {
            self.marks.push(mark);
        }
    }

    fn push(&mut self, record: &Value) {
        let when = millis(record).unwrap_or(self.end);
        self.end = self.end.max(when);
        match at(record, "type").as_str() {
            Some("custom-title") => {
                self.custom = at(record, "customTitle")
                    .as_str()
                    .filter(|s| !s.trim().is_empty())
                    .map(str::to_owned)
                    .or(self.custom.take());
            }
            Some("ai-title") => {
                self.ai = at(record, "aiTitle")
                    .as_str()
                    .filter(|s| !s.trim().is_empty())
                    .map(str::to_owned)
                    .or(self.ai.take());
            }
            Some("assistant") => self.assistant(record, when),
            Some("user") => self.user(record, when),
            _ => {}
        }
    }

    fn assistant(&mut self, record: &Value, when: i64) {
        let blocks = at(at(record, "message"), "content");
        for block in blocks.as_array().into_iter().flatten() {
            if *at(block, "type") != "tool_use" {
                continue;
            }
            let input = at(block, "input");
            let name = at(block, "name").as_str().unwrap_or("");
            let target = at(input, "file_path").as_str().unwrap_or("");
            let outside_html = target.ends_with(".html")
                && !self
                    .roots
                    .iter()
                    .any(|root| Path::new(target).starts_with(root));
            match name {
                "Skill" => {
                    if let Some(skill) = at(input, "skill").as_str() {
                        self.skills.push((skill.to_owned(), when));
                    }
                }
                "Write" | "Edit" | "MultiEdit" if outside_html => {
                    self.mark(HistoryMarkKind::Draft, when, None, None);
                }
                "Write" | "Edit" | "MultiEdit" | "NotebookEdit" => {
                    self.mark(HistoryMarkKind::Edit, when, None, None);
                }
                "Bash" => {
                    let command = at(input, "command").as_str().unwrap_or("");
                    if command.contains("rup pad ") {
                        self.pad(input.to_string().contains("```pick"), when);
                    }
                    let creates = command.contains("gh pr create")
                        || command.contains("gh issue create")
                        || (command.contains("gh api")
                            && (command.contains("POST") || command.contains("--input")));
                    if let (true, Some(id)) = (creates, at(block, "id").as_str()) {
                        self.pending.insert(id.to_owned(), "gh");
                    }
                }
                other if other.to_lowercase().contains("pad") => {
                    self.pad(input.to_string().contains("```pick"), when);
                }
                _ => {}
            }
        }
    }

    fn pad(&mut self, pick: bool, when: i64) {
        let kind = if pick {
            HistoryMarkKind::Draft
        } else {
            HistoryMarkKind::Pad
        };
        self.mark(kind, when, None, None);
    }

    fn user(&mut self, record: &Value, when: i64) {
        let content = at(at(record, "message"), "content");
        let mut text = String::new();
        let mut result = false;
        match content {
            Value::String(whole) => text.push_str(whole),
            Value::Array(blocks) => {
                for block in blocks {
                    match at(block, "type").as_str() {
                        Some("text") => {
                            text.push_str(at(block, "text").as_str().unwrap_or(""));
                        }
                        Some("image") => self.mark(HistoryMarkKind::Image, when, None, None),
                        Some("tool_result") => {
                            result = true;
                            self.result(block, when);
                        }
                        _ => {}
                    }
                }
            }
            _ => {}
        }
        if result || nobody(record, &text) {
            return;
        }
        if picture().is_some_and(|re| re.is_match(&text)) {
            self.mark(HistoryMarkKind::Image, when, None, None);
        }
        for word in text.split(|c: char| !(c.is_alphanumeric() || matches!(c, '-' | '_' | ':'))) {
            if !word.is_empty() && word.len() <= 64 && self.words.len() < MAX_WORDS {
                self.words.insert(word.to_owned());
            }
        }
        self.turns.push((when, hash(&text)));
        if self.first.is_none() || self.first.as_ref().is_some_and(|(at, _)| when < *at) {
            let mut kept = text;
            kept.truncate(kept.floor_char_boundary(FIRST_TEXT));
            self.first = Some((when, kept));
        }
    }

    fn result(&mut self, block: &Value, when: i64) {
        let Some(id) = at(block, "tool_use_id").as_str() else {
            return;
        };
        if self.pending.remove(id).is_none() {
            return;
        }
        let out = match at(block, "content") {
            Value::String(text) => text.clone(),
            Value::Array(parts) => parts
                .iter()
                .filter_map(|part| at(part, "text").as_str())
                .collect::<Vec<_>>()
                .join("\n"),
            _ => String::new(),
        };
        for found in made().into_iter().flat_map(|re| re.captures_iter(&out)) {
            let number = found[2].parse().ok();
            let kind = if &found[1] == "pull" {
                HistoryMarkKind::Pr
            } else {
                HistoryMarkKind::Issue
            };
            self.mark(kind, when, number, None);
        }
    }

    fn coarse(&mut self, line: &[u8]) {
        let text = String::from_utf8_lossy(line);
        let when = text
            .split_once("\"timestamp\":\"")
            .and_then(|(_, rest)| rest.split('"').next())
            .and_then(|time| time.parse::<jiff::Timestamp>().ok())
            .map_or(self.end, |time| time.as_millisecond());
        self.end = self.end.max(when);
        if text.contains("\"type\":\"image\"") {
            self.mark(HistoryMarkKind::Image, when, None, None);
        }
        if ["Edit", "Write", "MultiEdit"]
            .iter()
            .any(|name| text.contains(&format!("\"name\":\"{name}\"")))
        {
            self.mark(HistoryMarkKind::Edit, when, None, None);
        }
    }

    fn wanted(&self, line: &[u8]) -> bool {
        let has = |needle: &str| line.windows(needle.len()).any(|w| w == needle.as_bytes());
        [
            "\"type\":\"image\"",
            "\"name\":\"Edit\"",
            "\"name\":\"Write\"",
            "\"name\":\"MultiEdit\"",
            "\"name\":\"NotebookEdit\"",
            "\"name\":\"Skill\"",
            "\"name\":\"Bash\"",
            "rup pad ",
        ]
        .iter()
        .any(|needle| has(needle))
            || self.pending.keys().any(|id| has(id))
    }
}

fn read_whole(path: &Path, roots: &[PathBuf]) -> std::io::Result<Fold> {
    #[cfg(test)]
    OPENED.with(|log| log.borrow_mut().push((path.to_path_buf(), true)));
    let mut reader = BufReader::new(File::open(path)?);
    let mut fold = Fold {
        roots: roots.to_vec(),
        ..Fold::default()
    };
    loop {
        match next_line(&mut reader)? {
            Line::Eof => break,
            Line::Huge(kept) => {
                if fold.wanted(&kept) {
                    fold.coarse(&kept);
                }
            }
            Line::Text(line) => {
                if line.len() > LONG_LINE && !fold.wanted(&line) {
                    continue;
                }
                if let Ok(record) = serde_json::from_slice::<Value>(&line) {
                    fold.push(&record);
                }
            }
        }
    }
    Ok(fold)
}

pub(crate) struct Joined {
    pub(crate) id: String,
    pub(crate) start: i64,
    pub(crate) end: i64,
    pub(crate) first: Option<(i64, String)>,
    pub(crate) title: Option<String>,
    pub(crate) marks: Vec<HistoryMark>,
    pub(crate) turns: Vec<(i64, u64)>,
    pub(crate) words: HashSet<String>,
    pub(crate) skills: Vec<(String, i64)>,
}

fn join(files: &[&Head], roots: &[PathBuf]) -> Result<Joined, ()> {
    let first = files.first().ok_or(())?;
    let mut joined = Joined {
        id: first.key.clone(),
        start: first.start,
        end: 0,
        first: None,
        title: None,
        marks: Vec::new(),
        turns: Vec::new(),
        words: HashSet::new(),
        skills: Vec::new(),
    };
    for head in files {
        let fold = read_whole(&head.path, roots).map_err(drop)?;
        joined.start = joined.start.min(head.start);
        joined.end = joined.end.max(fold.end);
        if joined
            .first
            .as_ref()
            .is_none_or(|(at, _)| fold.first.as_ref().is_some_and(|(t, _)| t < at))
        {
            joined.first = fold.first.or(joined.first.take());
        }
        joined.title = fold.custom.or(fold.ai).or(joined.title.take());
        for mark in fold.marks {
            if !joined.marks.contains(&mark) {
                joined.marks.push(mark);
            }
        }
        joined.turns.extend(fold.turns);
        joined.words.extend(fold.words);
        joined.skills.extend(fold.skills);
    }
    joined.turns.sort_unstable();
    joined.turns.dedup();
    Ok(joined)
}

pub(crate) fn finish_ask(
    engine: &str,
    joined: Joined,
    step: Option<&AgentRecord>,
    sent: &[(String, String)],
) -> Option<HistoryAsk> {
    let (first_at, text) = joined.first.clone()?;
    let from = sent
        .iter()
        .find(|(body, _)| !body.is_empty() && text.contains(body.as_str()))
        .map_or_else(|| "user".to_owned(), |(_, sender)| sender.clone());
    let title = joined
        .title
        .filter(|title| title.trim() != text.trim())
        .map(|title| title.chars().take(MAX_HISTORY_TITLE).collect())
        .unwrap_or_default();
    let mut marks = joined.marks;
    for (name, when) in &joined.skills {
        let short = name.rsplit(':').next().unwrap_or(name);
        if joined.words.contains(name) || joined.words.contains(short) {
            let mark = HistoryMark {
                kind: HistoryMarkKind::Skill,
                at: *when,
                number: None,
                name: Some(name.clone()),
            };
            if !marks.contains(&mark) {
                marks.push(mark);
            }
        }
    }
    let later: Vec<i64> = joined
        .turns
        .iter()
        .map(|(at, _)| *at)
        .filter(|at| *at > first_at)
        .collect();
    for when in &later {
        marks.push(HistoryMark {
            kind: HistoryMarkKind::Reply,
            at: *when,
            number: None,
            name: None,
        });
    }
    if let Some(last) = later.last() {
        marks.push(HistoryMark {
            kind: HistoryMarkKind::Answer,
            at: *last,
            number: None,
            name: None,
        });
    }
    marks.sort_by_key(|mark| mark.at);
    Some(HistoryAsk {
        id: joined.id,
        engine: engine.to_owned(),
        start: joined.start,
        end: joined.end.max(joined.start),
        title,
        from,
        marks,
        todo: step.and_then(|record| record.todo.clone()),
    })
}

fn group_heads<'a>(heads: &'a [Head], records: &HistoryRecords) -> BTreeMap<String, Vec<&'a Head>> {
    let mut groups: BTreeMap<String, Vec<&Head>> = BTreeMap::new();
    for head in heads {
        let own = stem(&head.path);
        let owner = records
            .agents
            .iter()
            .find(|agent| agent.sessions.iter().any(|s| *s == own || *s == head.key));
        let group = owner.map_or_else(
            || head.key.clone(),
            |agent| format!("agent:{}", agent.agent),
        );
        groups.entry(group).or_default().push(head);
    }
    groups
}

impl ClaudeHistory {
    fn heads(&self, records: &HistoryRecords) -> (Vec<Head>, u32) {
        let mut heads = Vec::new();
        let mut unreadable = 0;
        let folders: Vec<String> = records.roots.iter().map(|root| mangled(root)).collect();
        let Ok(dirs) = std::fs::read_dir(&self.projects) else {
            return (heads, 0);
        };
        for dir in dirs.flatten() {
            let theirs = dir.file_name().to_string_lossy().into_owned();
            let maybe = folders.iter().any(|mine| theirs.starts_with(mine.as_str()));
            let Ok(files) = std::fs::read_dir(dir.path()) else {
                continue;
            };
            for file in files.flatten() {
                let path = file.path();
                if path.extension().is_none_or(|ext| ext != "jsonl")
                    || stem(&path).starts_with("agent-")
                {
                    continue;
                }
                match head_of(&path) {
                    Some((cwd, start, key, side)) => {
                        if !side
                            && records
                                .roots
                                .iter()
                                .any(|root| Path::new(&cwd).starts_with(root))
                        {
                            heads.push(Head { path, key, start });
                        }
                    }
                    None if maybe => unreadable += 1,
                    None => {}
                }
            }
        }
        (heads, unreadable)
    }
}

impl HistorySource for ClaudeHistory {
    fn engine(&self) -> &'static str {
        "claude-code"
    }

    fn first_message(&self, records: &HistoryRecords, id: &str) -> Option<AskMessage> {
        let (heads, _) = self.heads(records);
        let groups = group_heads(&heads, records);
        for (group, mut files) in groups {
            files.sort_by_key(|head| head.start);
            if files.first().is_none_or(|head| head.key != id) {
                continue;
            }
            let record = group
                .strip_prefix("agent:")
                .and_then(|agent| records.agents.iter().find(|r| r.agent == agent));
            let joined = join(&files, &records.roots).ok()?;
            let text = joined.first.clone()?.1;
            let ask = finish_ask("claude-code", joined, record, &records.sent)?;
            return Some(AskMessage {
                text,
                marks: ask.marks,
            });
        }
        None
    }

    fn read(&self, records: &HistoryRecords, query: &HistoryQuery) -> Result<EngineRead, RpcError> {
        let (heads, mut unreadable) = self.heads(records);
        let groups = group_heads(&heads, records);
        let sessions = u32::try_from(groups.len()).unwrap_or(u32::MAX);
        let record_of = |group: &str| {
            group
                .strip_prefix("agent:")
                .and_then(|id| records.agents.iter().find(|agent| agent.agent == id))
        };
        let mut ordered: Vec<(i64, String)> = groups
            .iter()
            .map(|(group, files)| {
                (
                    files.iter().map(|f| f.start).min().unwrap_or(0),
                    group.clone(),
                )
            })
            .collect();
        ordered.sort_by(|a, b| b.cmp(a));
        let mut asks = Vec::new();
        if let Some(todo) = query.todo {
            let mine: Vec<&(i64, String)> = ordered
                .iter()
                .filter(|(_, group)| {
                    record_of(group)
                        .and_then(|r| r.todo.as_ref())
                        .is_some_and(|t| t.id == todo)
                })
                .collect();
            let mut files: Vec<&Head> = Vec::new();
            for (_, group) in &mine {
                files.extend(groups.get(group).into_iter().flatten().copied());
            }
            files.sort_by_key(|head| head.start);
            if !files.is_empty() {
                match join(&files, &records.roots) {
                    Ok(joined) => {
                        let record = mine.first().and_then(|(_, g)| record_of(g));
                        asks.extend(finish_ask("claude-code", joined, record, &records.sent));
                    }
                    Err(()) => unreadable += 1,
                }
            }
            return Ok(EngineRead {
                asks,
                sessions,
                unreadable,
            });
        }
        for (start, group) in ordered {
            if asks.len() >= query.limit {
                break;
            }
            let record = record_of(&group);
            if record.is_some_and(|r| r.step)
                || query.since.is_some_and(|since| start < since)
                || query.before.is_some_and(|before| start >= before)
            {
                continue;
            }
            let mut files = groups.get(&group).cloned().unwrap_or_default();
            files.sort_by_key(|head| head.start);
            match join(&files, &records.roots) {
                Ok(joined) => asks.extend(finish_ask("claude-code", joined, record, &records.sent)),
                Err(()) => unreadable += 1,
            }
        }
        Ok(EngineRead {
            asks,
            sessions,
            unreadable,
        })
    }
}

#[cfg(test)]
mod tests;
