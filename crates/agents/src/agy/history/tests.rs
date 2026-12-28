use std::fs;
use std::path::Path;

use contracts::history::HistoryMarkKind;
use rusqlite::Connection;
use serde_json::{Value, json};

use super::*;
use crate::history::AgentRecord;

const PROJECT: &str = "/work/app";

fn ts(n: i64) -> String {
    format!("2026-01-01T00:{:02}:{:02}.000Z", n / 60, n % 60)
}

fn ms(n: i64) -> i64 {
    1_767_225_600_000 + n * 1000
}

fn user(n: i64, text: &str) -> Value {
    json!({"type":"USER_INPUT","source":"USER_EXPLICIT","created_at":ts(n),"content":text})
}

fn call(n: i64, name: &str, args: Value) -> Value {
    json!({"type":"PLANNER_RESPONSE","source":"MODEL","created_at":ts(n),"content":"","tool_calls":[{"name":name,"args":args}]})
}

fn output(n: i64, text: &str) -> Value {
    json!({"type":"RUN_COMMAND","source":"MODEL","created_at":ts(n),"content":text})
}

fn setup(root: &Path) -> Connection {
    fs::create_dir_all(root.join("brain")).unwrap();
    let db = Connection::open(root.join("conversation_summaries.db")).unwrap();
    db.execute(
        "CREATE TABLE conversation_summaries (conversation_id TEXT, title TEXT, workspace_uris TEXT, parent_conversation_id TEXT, non_top_level INTEGER)",
        [],
    )
    .unwrap();
    db
}

fn put(root: &Path, db: &Connection, id: &str, title: &str, folder: &str, lines: &[Value]) {
    let dir = root
        .join("brain")
        .join(id)
        .join(".system_generated")
        .join("logs");
    fs::create_dir_all(&dir).unwrap();
    let text: Vec<String> = lines.iter().map(Value::to_string).collect();
    fs::write(dir.join("transcript.jsonl"), text.join("\n") + "\n").unwrap();
    db.execute(
        "INSERT INTO conversation_summaries VALUES (?1, ?2, ?3, '', 0)",
        (id, title, format!("[\"file://{folder}\"]")),
    )
    .unwrap();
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

fn read(home: &Path, records: &HistoryRecords, query: &HistoryQuery) -> EngineRead {
    AgyHistory {
        root: home.to_path_buf(),
    }
    .read(records, query)
    .unwrap()
}

#[test]
fn hu215_agy_asks_have_the_same_fields_and_marks() {
    let dir = tempfile::tempdir().unwrap();
    let db = setup(dir.path());
    put(
        dir.path(),
        &db,
        "a",
        "Deploy",
        PROJECT,
        &[
            user(1, "run /deploy with /tmp/shot.png"),
            call(2, "skill", json!({"skill":"deploy"})),
            call(3, "skill", json!({"skill":"other"})),
            call(4, "edit_file", json!({"TargetFile":"/work/app/x.rs"})),
            call(5, "write_file", json!({"TargetFile":"/tmp/mock.html"})),
            call(
                6,
                "run_command",
                json!({"CommandLine":"gh pr create --title x"}),
            ),
            output(7, "https://github.com/o/r/pull/42"),
            call(
                8,
                "run_command",
                json!({"CommandLine":"gh api -X POST repos/o/r/issues"}),
            ),
            output(9, "{\"html_url\":\"https://github.com/o/r/issues/7\"}"),
            call(10, "run_command", json!({"CommandLine":"gh pr view 9"})),
            output(11, "https://github.com/o/r/pull/9"),
            user(12, "thanks"),
        ],
    );
    let page = read(dir.path(), &records(vec![]), &query(10));
    let ask = &page.asks[0];
    assert_eq!(
        (
            ask.id.as_str(),
            ask.engine.as_str(),
            ask.title.as_str(),
            ask.from.as_str()
        ),
        ("a", "agy", "Deploy", "user")
    );
    assert_eq!((ask.start, ask.end), (ms(1), ms(12)));
    let marks: Vec<(HistoryMarkKind, Option<u32>, Option<&str>)> = ask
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
            (Pr, Some(42), None),
            (Issue, Some(7), None),
            (Reply, None, None),
            (Answer, None, None),
        ]
    );
}

#[test]
fn hu215_the_workspace_comes_from_the_summaries_db_read_only() {
    let dir = tempfile::tempdir().unwrap();
    let db = setup(dir.path());
    put(
        dir.path(),
        &db,
        "mine",
        "",
        "/work/app/sub",
        &[user(1, "go")],
    );
    put(dir.path(), &db, "other", "", "/work/else", &[user(2, "go")]);
    db.execute(
        "INSERT INTO conversation_summaries VALUES ('child', '', '[\"file:///work/app\"]', 'mine', 1)",
        [],
    )
    .unwrap();
    let before = fs::metadata(dir.path().join("conversation_summaries.db"))
        .unwrap()
        .modified()
        .unwrap();
    let page = read(dir.path(), &records(vec![]), &query(10));
    let ids: Vec<&str> = page.asks.iter().map(|ask| ask.id.as_str()).collect();
    assert_eq!(ids, ["mine"]);
    assert_eq!(page.sessions, 1);
    let after = fs::metadata(dir.path().join("conversation_summaries.db"))
        .unwrap()
        .modified()
        .unwrap();
    assert_eq!(before, after);
}

#[test]
fn hu215_unreadable_agy_conversations_are_counted() {
    let dir = tempfile::tempdir().unwrap();
    let db = setup(dir.path());
    put(dir.path(), &db, "ok", "", PROJECT, &[user(1, "go")]);
    db.execute(
        "INSERT INTO conversation_summaries VALUES ('lost', '', '[\"file:///work/app\"]', '', 0)",
        [],
    )
    .unwrap();
    let page = read(dir.path(), &records(vec![]), &query(10));
    assert_eq!((page.asks.len(), page.sessions, page.unreadable), (1, 2, 1));

    let bare = tempfile::tempdir().unwrap();
    fs::create_dir_all(bare.path().join("brain").join("x")).unwrap();
    let old = Connection::open(bare.path().join("conversation_summaries.db")).unwrap();
    old.execute(
        "CREATE TABLE conversation_summaries (conversation_id TEXT, title TEXT)",
        [],
    )
    .unwrap();
    let page = read(bare.path(), &records(vec![]), &query(10));
    assert_eq!((page.asks.len(), page.sessions, page.unreadable), (0, 1, 1));
}

#[test]
fn hu215_both_engines_in_one_answer() {
    let dir = tempfile::tempdir().unwrap();
    let db = setup(dir.path());
    put(
        dir.path(),
        &db,
        "a",
        "",
        PROJECT,
        &[user(1, "go"), user(2, "again")],
    );
    put(dir.path(), &db, "b", "", PROJECT, &[user(3, "step")]);
    let step = AgentRecord {
        agent: "9".into(),
        sessions: vec!["b".into()],
        step: true,
        todo: None,
    };
    let source = AgyHistory {
        root: dir.path().to_path_buf(),
    };
    let answer =
        crate::history::read_history(&[&source], &records(vec![step]), &query(10)).unwrap();
    assert_eq!(answer.asks.len(), 1);
    assert_eq!(answer.asks[0].engine, "agy");
    assert_eq!(answer.engines[0].engine, "agy");
    assert_eq!(answer.engines[0].sessions, 2);
}

#[test]
fn hu215_no_message_text_leaves() {
    let dir = tempfile::tempdir().unwrap();
    let db = setup(dir.path());
    put(
        dir.path(),
        &db,
        "a",
        "",
        PROJECT,
        &[user(1, "secret words")],
    );
    let page = read(dir.path(), &records(vec![]), &query(10));
    assert_eq!(page.asks.len(), 1);
    assert!(!format!("{:?}", page.asks).contains("secret"));
}

#[test]
fn hu215_the_reader_is_rooted_at_the_antigravity_cli_folder() {
    let home = tempfile::tempdir().unwrap();
    let root = home.path().join(".gemini").join("antigravity-cli");
    let db = setup(&root);
    put(&root, &db, "mine", "", "/work/app", &[user(1, "go")]);
    let page = AgyHistory::new(home.path())
        .read(&records(vec![]), &query(10))
        .unwrap();
    let ids: Vec<&str> = page.asks.iter().map(|ask| ask.id.as_str()).collect();
    assert_eq!(ids, ["mine"]);
}
