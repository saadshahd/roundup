use std::fs;
use std::path::Path;

use serde_json::{Value, json};

use contracts::history::HistoryTodo;

use super::*;
use crate::history::HistorySource;

const PROJECT: &str = "/work/app";

fn ts(n: i64) -> String {
    format!("2026-01-01T00:{:02}:{:02}.000Z", n / 60, n % 60)
}

fn ms(n: i64) -> i64 {
    1_767_225_600_000 + n * 1000
}

fn user(n: i64, cwd: &str, session: &str, text: &str) -> Value {
    json!({"type":"user","timestamp":ts(n),"cwd":cwd,"sessionId":session,"message":{"role":"user","content":text}})
}

fn tool(n: i64, session: &str, id: &str, name: &str, input: Value) -> Value {
    json!({"type":"assistant","timestamp":ts(n),"cwd":PROJECT,"sessionId":session,"message":{"content":[{"type":"tool_use","id":id,"name":name,"input":input}]}})
}

fn result(n: i64, session: &str, id: &str, out: &str) -> Value {
    json!({"type":"user","timestamp":ts(n),"cwd":PROJECT,"sessionId":session,"message":{"content":[{"type":"tool_result","tool_use_id":id,"content":out}]}})
}

fn put(root: &Path, folder: &str, name: &str, lines: &[Value]) {
    let dir = root.join("projects").join(folder);
    fs::create_dir_all(&dir).unwrap();
    let text: Vec<String> = lines.iter().map(Value::to_string).collect();
    fs::write(dir.join(name), text.join("\n") + "\n").unwrap();
}

fn records(agents: Vec<AgentRecord>) -> HistoryRecords {
    HistoryRecords {
        roots: vec![PROJECT.into()],
        agents,
        sent: Vec::new(),
    }
}

fn query(limit: usize) -> HistoryQuery {
    HistoryQuery {
        since: None,
        before: None,
        limit,
        todo: None,
    }
}

fn read(root: &Path, records: &HistoryRecords, query: &HistoryQuery) -> EngineRead {
    ClaudeHistory {
        projects: root.join("projects"),
    }
    .read(records, query)
    .unwrap()
}

fn plain(root: &Path, id: &str, at: i64, text: &str) {
    put(
        root,
        "-work-app",
        &format!("{id}.jsonl"),
        &[user(at, PROJECT, id, text)],
    );
}

fn kinds(ask: &HistoryAsk) -> Vec<HistoryMarkKind> {
    ask.marks.iter().map(|mark| mark.kind).collect()
}

#[test]
fn hu200_a_page_is_newest_first_and_at_most_200() {
    let dir = tempfile::tempdir().unwrap();
    for n in 0..5 {
        plain(dir.path(), &format!("s{n}"), n, "go");
    }
    let page = read(dir.path(), &records(vec![]), &query(3));
    let ids: Vec<&str> = page.asks.iter().map(|ask| ask.id.as_str()).collect();
    assert_eq!(ids, ["s4", "s3", "s2"]);
    assert_eq!(page.sessions, 5);
}

#[test]
fn hu200_since_and_before_go_by_start() {
    let dir = tempfile::tempdir().unwrap();
    for n in 0..5 {
        plain(dir.path(), &format!("s{n}"), n, "go");
    }
    let q = HistoryQuery {
        since: Some(ms(1)),
        before: Some(ms(3)),
        limit: 10,
        todo: None,
    };
    let page = read(dir.path(), &records(vec![]), &q);
    let ids: Vec<&str> = page.asks.iter().map(|ask| ask.id.as_str()).collect();
    assert_eq!(ids, ["s2", "s1"]);
}

#[test]
fn hu200_resumed_session_is_one_ask() {
    let dir = tempfile::tempdir().unwrap();
    put(
        dir.path(),
        "-work-app",
        "a.jsonl",
        &[user(1, PROJECT, "a", "first")],
    );
    put(
        dir.path(),
        "-work-app",
        "b.jsonl",
        &[user(5, PROJECT, "b", "again")],
    );
    let agent = AgentRecord {
        agent: "7".into(),
        sessions: vec!["a".into(), "b".into()],
        step: false,
        todo: None,
    };
    let page = read(dir.path(), &records(vec![agent]), &query(10));
    assert_eq!(page.asks.len(), 1);
    assert_eq!((page.asks[0].start, page.asks[0].end), (ms(1), ms(5)));
    assert_eq!(
        kinds(&page.asks[0]),
        [HistoryMarkKind::Reply, HistoryMarkKind::Answer]
    );
}

#[test]
fn hu200_subagents_and_step_agents_are_no_ask() {
    let dir = tempfile::tempdir().unwrap();
    plain(dir.path(), "top", 1, "top");
    plain(dir.path(), "step", 2, "step");
    put(
        dir.path(),
        "-work-app",
        "agent-x.jsonl",
        &[user(3, PROJECT, "x", "sub")],
    );
    let mut side = user(4, PROJECT, "y", "side");
    side["isSidechain"] = json!(true);
    put(dir.path(), "-work-app", "y.jsonl", &[side]);
    let step = AgentRecord {
        agent: "9".into(),
        sessions: vec!["step".into()],
        step: true,
        todo: None,
    };
    let page = read(dir.path(), &records(vec![step]), &query(10));
    let ids: Vec<&str> = page.asks.iter().map(|ask| ask.id.as_str()).collect();
    assert_eq!(ids, ["top"]);
}

#[test]
fn hu200_title_and_from() {
    let dir = tempfile::tempdir().unwrap();
    let long = "t".repeat(200);
    put(
        dir.path(),
        "-work-app",
        "a.jsonl",
        &[
            user(1, PROJECT, "a", "please fix the bug"),
            json!({"type":"ai-title","aiTitle":"old"}),
            json!({"type":"custom-title","customTitle":long}),
        ],
    );
    put(
        dir.path(),
        "-work-app",
        "b.jsonl",
        &[
            user(2, PROJECT, "b", "same words"),
            json!({"type":"ai-title","aiTitle":"same words"}),
        ],
    );
    let mut rec = records(vec![]);
    rec.sent.push(("fix the bug".into(), "agent:3".into()));
    let page = read(dir.path(), &rec, &query(10));
    assert_eq!(page.asks[1].title.chars().count(), 80);
    assert_eq!(page.asks[1].from, "agent:3");
    assert_eq!(
        (page.asks[0].title.as_str(), page.asks[0].from.as_str()),
        ("", "user")
    );
}

#[test]
fn hu200_nobody_text_is_passed_over() {
    let dir = tempfile::tempdir().unwrap();
    put(
        dir.path(),
        "-work-app",
        "a.jsonl",
        &[
            user(
                1,
                PROJECT,
                "a",
                "<task-notification>done</task-notification>",
            ),
            user(2, PROJECT, "a", "the real ask"),
        ],
    );
    put(
        dir.path(),
        "-work-app",
        "b.jsonl",
        &[user(
            3,
            PROJECT,
            "b",
            "<system-reminder>x</system-reminder>",
        )],
    );
    let page = read(dir.path(), &records(vec![]), &query(10));
    assert_eq!(page.asks.len(), 1);
    assert_eq!(page.asks[0].id, "a");
    assert!(kinds(&page.asks[0]).is_empty());
}

#[test]
fn hu200_each_mark_is_found() {
    let dir = tempfile::tempdir().unwrap();
    let a = "a";
    put(
        dir.path(),
        "-work-app",
        "a.jsonl",
        &[
            user(1, PROJECT, a, "run /deploy with /tmp/shot.png"),
            tool(2, a, "t1", "Skill", json!({"skill":"deploy"})),
            tool(3, a, "t2", "Skill", json!({"skill":"other"})),
            tool(4, a, "t3", "Edit", json!({"file_path":"/work/app/x.rs"})),
            tool(5, a, "t4", "Write", json!({"file_path":"/tmp/mock.html"})),
            tool(
                6,
                a,
                "t5",
                "mcp__roundup__pad_append",
                json!({"text":"notes"}),
            ),
            tool(
                7,
                a,
                "t6",
                "Bash",
                json!({"command":"gh pr create --title x"}),
            ),
            result(8, a, "t6", "https://github.com/o/r/pull/42"),
            tool(
                9,
                a,
                "t7",
                "Bash",
                json!({"command":"gh api -X POST repos/o/r/issues"}),
            ),
            result(
                10,
                a,
                "t7",
                "{\"html_url\":\"https://github.com/o/r/issues/7\"}",
            ),
            user(11, PROJECT, a, "thanks"),
        ],
    );
    let page = read(dir.path(), &records(vec![]), &query(10));
    let marks: Vec<(HistoryMarkKind, Option<u32>, Option<&str>)> = page.asks[0]
        .marks
        .iter()
        .map(|m| (m.kind, m.number, m.name.as_deref()))
        .collect();
    use HistoryMarkKind::*;
    assert_eq!(
        marks,
        [
            (Image, None, None),
            (Skill, None, Some("deploy")),
            (Edit, None, None),
            (Draft, None, None),
            (Pad, None, None),
            (Pr, Some(42), None),
            (Issue, Some(7), None),
            (Reply, None, None),
            (Answer, None, None),
        ]
    );
}

#[test]
fn hu200_a_pick_pad_is_a_draft_not_a_pad() {
    let dir = tempfile::tempdir().unwrap();
    put(
        dir.path(),
        "-work-app",
        "a.jsonl",
        &[
            user(1, PROJECT, "a", "go"),
            tool(
                2,
                "a",
                "t",
                "mcp__roundup__pad_create",
                json!({"text":"```pick\n1\n```"}),
            ),
        ],
    );
    let page = read(dir.path(), &records(vec![]), &query(10));
    assert_eq!(kinds(&page.asks[0]), [HistoryMarkKind::Draft]);
}

#[test]
fn hu200_a_pr_only_read_is_no_mark() {
    let dir = tempfile::tempdir().unwrap();
    put(
        dir.path(),
        "-work-app",
        "a.jsonl",
        &[
            user(1, PROJECT, "a", "go"),
            tool(2, "a", "t", "Bash", json!({"command":"gh pr view 9"})),
            result(3, "a", "t", "https://github.com/o/r/pull/9"),
        ],
    );
    let page = read(dir.path(), &records(vec![]), &query(10));
    assert!(page.asks[0].marks.is_empty());
}

#[test]
fn hu200_worktree_sessions_count() {
    let dir = tempfile::tempdir().unwrap();
    plain(dir.path(), "here", 1, "go");
    put(
        dir.path(),
        "-gone-tree",
        "w.jsonl",
        &[user(2, "/gone/tree", "w", "go")],
    );
    put(
        dir.path(),
        "-other",
        "o.jsonl",
        &[user(3, "/other", "o", "go")],
    );
    let mut rec = records(vec![]);
    rec.roots.push("/gone/tree".into());
    let page = read(dir.path(), &rec, &query(10));
    assert_eq!(page.asks.len(), 2);
    assert_eq!(page.sessions, 2);
}

#[test]
fn hu200_unreadable_sessions_are_counted() {
    let dir = tempfile::tempdir().unwrap();
    plain(dir.path(), "ok", 1, "go");
    let folder = dir.path().join("projects/-work-app");
    fs::write(folder.join("bad.jsonl"), "not json\n").unwrap();
    let page = read(dir.path(), &records(vec![]), &query(10));
    assert_eq!((page.asks.len(), page.sessions, page.unreadable), (1, 1, 1));
}

#[test]
fn hu200_todo_gives_one_entry_of_all_its_agents() {
    let dir = tempfile::tempdir().unwrap();
    put(
        dir.path(),
        "-work-app",
        "a.jsonl",
        &[
            user(1, PROJECT, "a", "step one"),
            tool(2, "a", "t", "Edit", json!({"file_path":"/work/app/x"})),
        ],
    );
    put(
        dir.path(),
        "-work-app",
        "b.jsonl",
        &[
            user(5, PROJECT, "b", "step two"),
            tool(6, "b", "u", "Bash", json!({"command":"gh pr create"})),
            result(7, "b", "u", "https://github.com/o/r/pull/3"),
        ],
    );
    plain(dir.path(), "z", 9, "unrelated");
    let todo = HistoryTodo {
        id: 4,
        pr: Some(3),
        done: true,
    };
    let agents = ["a", "b"]
        .map(|s| AgentRecord {
            agent: s.into(),
            sessions: vec![s.into()],
            step: true,
            todo: Some(todo.clone()),
        })
        .into();
    let q = HistoryQuery {
        since: None,
        before: None,
        limit: 10,
        todo: Some(4),
    };
    let page = read(dir.path(), &records(agents), &q);
    assert_eq!(page.asks.len(), 1);
    let ask = &page.asks[0];
    assert_eq!((ask.id.as_str(), ask.start, ask.end), ("a", ms(1), ms(7)));
    assert_eq!(
        kinds(ask),
        [
            HistoryMarkKind::Edit,
            HistoryMarkKind::Reply,
            HistoryMarkKind::Answer,
            HistoryMarkKind::Pr
        ]
    );
    assert_eq!(ask.todo, Some(todo));
}

#[test]
fn hu200_a_line_over_a_megabyte_is_read_by_line() {
    let dir = tempfile::tempdir().unwrap();
    let blob = "x".repeat(6 * 1024 * 1024);
    put(
        dir.path(),
        "-work-app",
        "a.jsonl",
        &[
            user(1, PROJECT, "a", "go"),
            json!({"type":"user","timestamp":ts(2),"message":{"content":[{"type":"tool_result","tool_use_id":"q","content":blob}]}}),
            tool(3, "a", "t", "Edit", json!({"file_path":"/work/app/x"})),
        ],
    );
    let page = read(dir.path(), &records(vec![]), &query(10));
    assert_eq!(kinds(&page.asks[0]), [HistoryMarkKind::Edit]);
}

fn opened() -> Vec<(String, bool)> {
    OPENED.with(|log| {
        log.borrow()
            .iter()
            .map(|(path, whole)| (stem(path), *whole))
            .collect()
    })
}

#[test]
fn hu200_only_returned_files_are_read_whole() {
    let dir = tempfile::tempdir().unwrap();
    for n in 0..5 {
        plain(dir.path(), &format!("s{n}"), n, "go");
    }
    OPENED.with(|log| log.borrow_mut().clear());
    let page = read(dir.path(), &records(vec![]), &query(2));
    assert_eq!(page.asks.len(), 2);
    let log = opened();
    let mut whole: Vec<&str> = log
        .iter()
        .filter(|(_, whole)| *whole)
        .map(|(id, _)| id.as_str())
        .collect();
    whole.sort_unstable();
    assert_eq!(whole, ["s3", "s4"]);
    for n in 0..5 {
        let id = format!("s{n}");
        assert!(log.contains(&(id, false)));
    }
}

#[test]
fn hu200_nothing_is_read_before_the_call() {
    let dir = tempfile::tempdir().unwrap();
    plain(dir.path(), "a", 1, "go");
    OPENED.with(|log| log.borrow_mut().clear());
    let source = ClaudeHistory {
        projects: dir.path().join("projects"),
    };
    let records = records(vec![]);
    let query = query(10);
    assert!(opened().is_empty());
    source.read(&records, &query).unwrap();
    assert!(!opened().is_empty());
}

#[test]
fn hu200_no_message_text_leaves() {
    let dir = tempfile::tempdir().unwrap();
    put(
        dir.path(),
        "-work-app",
        "a.jsonl",
        &[user(1, PROJECT, "a", "SECRET-TEXT-1f3a")],
    );
    put(
        dir.path(),
        "-work-app",
        "b.jsonl",
        &[user(2, PROJECT, "b", "SECRET-TEXT-1f3a")],
    );
    fs::write(
        dir.path().join("projects/-work-app/bad.jsonl"),
        "SECRET-TEXT-1f3a\n",
    )
    .unwrap();
    let source = ClaudeHistory {
        projects: dir.path().join("projects"),
    };
    let answer = crate::history::read_history(&[&source], &records(vec![]), &query(10)).unwrap();
    let text = serde_json::to_string(&answer).unwrap();
    assert!(!text.contains("SECRET-TEXT-1f3a"));
    assert_eq!(answer.engines[0].unreadable, 1);
    let failed = crate::history::read_history(&[&source], &records(vec![]), &query(0));
    if let Err(err) = failed {
        assert!(!err.message.contains("SECRET-TEXT-1f3a"));
    }
}
