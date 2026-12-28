use std::collections::{BTreeMap, HashSet};
use std::fs::File;
use std::io::BufReader;
use std::path::{Path, PathBuf};

use contracts::history::{HistoryMark, HistoryMarkKind};
use regex::Regex;
use rpc::RpcError;
use rusqlite::{Connection, OpenFlags};
use serde_json::Value;

use crate::claude_code::history::{
    Joined, Line, finish_ask, hash, made, next_line, nobody, picture,
};
use crate::history::{AskMessage, EngineRead, HistoryQuery, HistoryRecords, HistorySource};

const HEAD_LINES: usize = 40;
const FIRST_TEXT: usize = 64 * 1024;
const MAX_WORDS: usize = 20_000;
const TRANSCRIPT: [&str; 3] = [".system_generated", "logs", "transcript.jsonl"];

pub struct AgyHistory {
    root: PathBuf,
}

impl AgyHistory {
    pub fn new(home: &Path) -> Self {
        Self {
            root: home.join(".gemini").join("antigravity-cli"),
        }
    }
}

struct Conversation {
    id: String,
    path: PathBuf,
}

fn nothing() -> &'static Value {
    static NULL: Value = Value::Null;
    &NULL
}

fn field<'a>(value: &'a Value, key: &str) -> &'a Value {
    value.get(key).unwrap_or(nothing())
}

fn millis(record: &Value) -> Option<i64> {
    field(record, "created_at")
        .as_str()
        .and_then(|text| text.parse::<jiff::Timestamp>().ok())
        .map(|time| time.as_millisecond())
}

fn uri_path(uri: &str) -> &str {
    uri.strip_prefix("file://").unwrap_or(uri)
}

fn workspaces_of(raw: &str) -> Vec<String> {
    let trimmed = raw.trim();
    if let Ok(Value::Array(items)) = serde_json::from_str::<Value>(trimmed) {
        return items
            .iter()
            .filter_map(Value::as_str)
            .map(|uri| uri_path(uri).to_owned())
            .collect();
    }
    trimmed
        .split(|c: char| c == ',' || c.is_whitespace())
        .filter(|part| !part.is_empty())
        .map(|uri| uri_path(uri).to_owned())
        .collect()
}

struct Summary {
    id: String,
    title: String,
    workspaces: Vec<String>,
}

fn summaries(db: &Path) -> Result<Vec<Summary>, rusqlite::Error> {
    let conn = Connection::open_with_flags(db, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let mut stmt = conn.prepare(
        "SELECT conversation_id, title, workspace_uris, parent_conversation_id, non_top_level
         FROM conversation_summaries",
    )?;
    let rows = stmt.query_map([], |row| {
        let text = |index: usize| -> rusqlite::Result<String> {
            Ok(row
                .get::<_, Option<String>>(index)
                .unwrap_or(None)
                .unwrap_or_default())
        };
        let nested = row.get::<_, Option<i64>>(4).unwrap_or(None).unwrap_or(0) != 0;
        let parent = text(3)?;
        Ok((
            Summary {
                id: text(0)?,
                title: text(1)?,
                workspaces: workspaces_of(&text(2)?),
            },
            nested || !parent.is_empty(),
        ))
    })?;
    let mut all = Vec::new();
    for row in rows {
        let (summary, nested) = row?;
        if !nested {
            all.push(summary);
        }
    }
    Ok(all)
}

struct Fold {
    end: i64,
    first: Option<(i64, String)>,
    turns: Vec<(i64, u64)>,
    words: HashSet<String>,
    marks: Vec<HistoryMark>,
    skills: Vec<(String, i64)>,
    creating: bool,
    roots: Vec<PathBuf>,
}

fn creates(text: &str) -> bool {
    text.contains("gh pr create")
        || text.contains("gh issue create")
        || (text.contains("gh api") && (text.contains("POST") || text.contains("--input")))
}

fn written_paths(args: &Value) -> Vec<String> {
    let mut found = Vec::new();
    if let Value::Object(map) = args {
        for (key, value) in map {
            let key = key.to_lowercase();
            if matches!(
                key.as_str(),
                "targetfile" | "absolutepath" | "file_path" | "path" | "filepath"
            ) {
                found.extend(value.as_str().map(str::to_owned));
            }
        }
    }
    found
}

impl Fold {
    fn mark(&mut self, kind: HistoryMarkKind, at: i64, number: Option<u32>) {
        let mark = HistoryMark {
            kind,
            at,
            number,
            name: None,
        };
        if !self.marks.contains(&mark) {
            self.marks.push(mark);
        }
    }

    fn push(&mut self, record: &Value) {
        let when = millis(record).unwrap_or(self.end);
        self.end = self.end.max(when);
        let text = field(record, "content").as_str().unwrap_or("");
        let source = field(record, "source").as_str().unwrap_or("");
        let kind = field(record, "type").as_str().unwrap_or("");
        if source == "USER_EXPLICIT" && kind == "USER_INPUT" {
            self.user(record, text, when);
            return;
        }
        let calls = field(record, "tool_calls").as_array();
        if self.creating {
            self.result(text, when);
            if calls.is_some_and(|calls| !calls.is_empty()) {
                self.creating = false;
            }
        }
        for call in calls.into_iter().flatten() {
            self.call(call, when);
        }
    }

    fn call(&mut self, call: &Value, when: i64) {
        let name = field(call, "name").as_str().unwrap_or("");
        let mut args = field(call, "args").clone();
        if let Value::String(raw) = &args {
            args = serde_json::from_str(raw).unwrap_or(Value::Null);
        }
        let target = written_paths(&args).into_iter().next().unwrap_or_default();
        let writes = matches!(
            name,
            "write_file"
                | "edit_file"
                | "write_to_file"
                | "replace_file_content"
                | "multi_replace_file_content"
        );
        if writes {
            let outside_html = target.ends_with(".html")
                && !self
                    .roots
                    .iter()
                    .any(|root| Path::new(&target).starts_with(root));
            let kind = if outside_html {
                HistoryMarkKind::Draft
            } else {
                HistoryMarkKind::Edit
            };
            self.mark(kind, when, None);
        }
        let flat = args.to_string();
        if matches!(name, "skill" | "use_skill" | "invoke_skill") {
            let used = ["skill", "name", "SkillName"]
                .iter()
                .find_map(|key| field(&args, key).as_str());
            if let Some(skill) = used {
                self.skills.push((skill.to_owned(), when));
            }
        }
        if name == "run_command" {
            if flat.contains("rup pad ") {
                self.pad(flat.contains("```pick"), when);
            }
            self.creating = creates(&flat);
        } else if name.to_lowercase().contains("pad") {
            self.pad(flat.contains("```pick"), when);
        }
    }

    fn pad(&mut self, pick: bool, when: i64) {
        let kind = if pick {
            HistoryMarkKind::Draft
        } else {
            HistoryMarkKind::Pad
        };
        self.mark(kind, when, None);
    }

    fn result(&mut self, out: &str, when: i64) {
        let mut any = false;
        for found in made().into_iter().flat_map(|re| re.captures_iter(out)) {
            any = true;
            let kind = if &found[1] == "pull" {
                HistoryMarkKind::Pr
            } else {
                HistoryMarkKind::Issue
            };
            self.mark(kind, when, found[2].parse().ok());
        }
        if any {
            self.creating = false;
        }
    }

    fn user(&mut self, record: &Value, text: &str, when: i64) {
        if nobody(record, text) {
            return;
        }
        if picture().is_some_and(|re: &Regex| re.is_match(text)) {
            self.mark(HistoryMarkKind::Image, when, None);
        }
        for word in text.split(|c: char| !(c.is_alphanumeric() || matches!(c, '-' | '_' | ':'))) {
            if !word.is_empty() && word.len() <= 64 && self.words.len() < MAX_WORDS {
                self.words.insert(word.to_owned());
            }
        }
        self.turns.push((when, hash(text)));
        if self.first.as_ref().is_none_or(|(at, _)| when < *at) {
            let mut kept = text.to_owned();
            kept.truncate(kept.floor_char_boundary(FIRST_TEXT));
            self.first = Some((when, kept));
        }
    }
}

fn start_of(path: &Path) -> Option<i64> {
    let mut reader = BufReader::new(File::open(path).ok()?);
    for _ in 0..HEAD_LINES {
        match next_line(&mut reader).ok()? {
            Line::Eof => return None,
            Line::Text(line) => {
                if let Some(at) = serde_json::from_slice::<Value>(&line)
                    .ok()
                    .and_then(|record| millis(&record))
                {
                    return Some(at);
                }
            }
            Line::Huge(_) => {}
        }
    }
    None
}

fn read_whole(path: &Path, roots: &[PathBuf]) -> std::io::Result<Fold> {
    let mut reader = BufReader::new(File::open(path)?);
    let mut fold = Fold {
        end: 0,
        first: None,
        turns: Vec::new(),
        words: HashSet::new(),
        marks: Vec::new(),
        skills: Vec::new(),
        creating: false,
        roots: roots.to_vec(),
    };
    loop {
        match next_line(&mut reader)? {
            Line::Eof => break,
            Line::Huge(_) => {}
            Line::Text(line) => {
                if let Ok(record) = serde_json::from_slice::<Value>(&line) {
                    fold.push(&record);
                }
            }
        }
    }
    Ok(fold)
}

type Found = (Vec<Conversation>, BTreeMap<String, String>, u32);

struct Head<'a> {
    conversation: &'a Conversation,
    start: i64,
}

fn join(files: &[&Head], roots: &[PathBuf], titles: &BTreeMap<String, String>) -> Option<Joined> {
    let first = files.first()?;
    let mut joined = Joined {
        id: first.conversation.id.clone(),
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
        let fold = read_whole(&head.conversation.path, roots).ok()?;
        joined.start = joined.start.min(head.start);
        joined.end = joined.end.max(fold.end);
        if joined
            .first
            .as_ref()
            .is_none_or(|(at, _)| fold.first.as_ref().is_some_and(|(t, _)| t < at))
        {
            joined.first = fold.first.or(joined.first.take());
        }
        let title = titles.get(&head.conversation.id).filter(|t| !t.is_empty());
        joined.title = title.cloned().or(joined.title.take());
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
    Some(joined)
}

impl AgyHistory {
    fn conversations(&self, records: &HistoryRecords) -> Result<Found, RpcError> {
        let db = self.root.join("conversation_summaries.db");
        if !db.exists() {
            return Ok((Vec::new(), BTreeMap::new(), 0));
        }
        let brain = self.root.join("brain");
        let rows = match summaries(&db) {
            Ok(rows) => rows,
            Err(_) => {
                let folders = std::fs::read_dir(&brain)
                    .map(|dir| dir.flatten().filter(|e| e.path().is_dir()).count())
                    .unwrap_or(0);
                return Ok((
                    Vec::new(),
                    BTreeMap::new(),
                    u32::try_from(folders).unwrap_or(u32::MAX),
                ));
            }
        };
        let mut conversations = Vec::new();
        let mut titles = BTreeMap::new();
        for row in rows {
            if !row.workspaces.iter().any(|path| {
                records
                    .roots
                    .iter()
                    .any(|root| Path::new(path).starts_with(root))
            }) {
                continue;
            }
            let path = TRANSCRIPT
                .iter()
                .fold(brain.join(&row.id), |p, part| p.join(part));
            titles.insert(row.id.clone(), row.title);
            conversations.push(Conversation { id: row.id, path });
        }
        Ok((conversations, titles, 0))
    }
}

impl HistorySource for AgyHistory {
    fn engine(&self) -> &'static str {
        "agy"
    }

    fn first_message(&self, records: &HistoryRecords, id: &str) -> Option<AskMessage> {
        let (conversations, titles, _) = self.conversations(records).ok()?;
        let mut heads = Vec::new();
        for conversation in &conversations {
            if let Some(start) = start_of(&conversation.path) {
                heads.push(Head {
                    conversation,
                    start,
                });
            }
        }
        let mut groups: BTreeMap<String, Vec<&Head>> = BTreeMap::new();
        for head in &heads {
            let owner = records
                .agents
                .iter()
                .find(|agent| agent.sessions.contains(&head.conversation.id));
            let group = owner.map_or_else(
                || head.conversation.id.clone(),
                |agent| format!("agent:{}", agent.agent),
            );
            groups.entry(group).or_default().push(head);
        }
        for (group, mut files) in groups {
            files.sort_by_key(|head| head.start);
            if files.first().is_none_or(|head| head.conversation.id != id) {
                continue;
            }
            let record = group
                .strip_prefix("agent:")
                .and_then(|agent| records.agents.iter().find(|r| r.agent == agent));
            let joined = join(&files, &records.roots, &titles)?;
            let text = joined.first.clone()?.1;
            let ask = finish_ask("agy", joined, record, &records.sent)?;
            return Some(AskMessage {
                text,
                marks: ask.marks,
            });
        }
        None
    }

    fn read(&self, records: &HistoryRecords, query: &HistoryQuery) -> Result<EngineRead, RpcError> {
        let (conversations, titles, mut unreadable) = self.conversations(records)?;
        let mut heads = Vec::new();
        for conversation in &conversations {
            match start_of(&conversation.path) {
                Some(start) => heads.push(Head {
                    conversation,
                    start,
                }),
                None => unreadable += 1,
            }
        }
        let mut groups: BTreeMap<String, Vec<&Head>> = BTreeMap::new();
        for head in &heads {
            let owner = records
                .agents
                .iter()
                .find(|agent| agent.sessions.contains(&head.conversation.id));
            let group = owner.map_or_else(
                || head.conversation.id.clone(),
                |agent| format!("agent:{}", agent.agent),
            );
            groups.entry(group).or_default().push(head);
        }
        let sessions = u32::try_from(groups.len() + unreadable as usize).unwrap_or(u32::MAX);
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
                match join(&files, &records.roots, &titles) {
                    Some(joined) => {
                        let record = mine.first().and_then(|(_, g)| record_of(g));
                        asks.extend(finish_ask("agy", joined, record, &records.sent));
                    }
                    None => unreadable += 1,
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
            match join(&files, &records.roots, &titles) {
                Some(joined) => asks.extend(finish_ask("agy", joined, record, &records.sent)),
                None => unreadable += 1,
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
