//! MC20: a report's Mark.

use super::*;
use crate::tests::{ask, daemon_in};

/// A Daemon whose Rail holds Agent 1, so its Signals apply.
fn daemon_with_agent(dir: &Path) -> Daemon {
    let db = storage::connect(dir).unwrap();
    db.execute(
        "INSERT OR IGNORE INTO nodes(id,kind,name,parent,ord) VALUES(1,'agent','Direct',NULL,0)",
        [],
    )
    .unwrap();
    let daemon = daemon_in(dir);
    daemon.agents.start_for_test("1", None).unwrap();
    daemon
}

async fn report_of(daemon: &Daemon, payload: Value, report: &str) -> Value {
    ask(
        daemon,
        &json!({"jsonrpc":"2.0","id":1,"method":"agent.signal","params":{
            "id":"1","attempt":"1","payload":payload,"report":report}})
        .to_string(),
    )
    .await
}

async fn report(daemon: &Daemon, report: &str) -> Value {
    report_of(daemon, json!({"hook_event_name":"Stop"}), report).await
}

fn mark(daemon: &Daemon, agent: &str) -> u64 {
    crate::data::read_mark(
        &rusqlite::Connection::open(daemon.data_dir.join("project.db")).unwrap(),
        agent,
    )
    .unwrap()
}

#[tokio::test]
async fn mc20_a_repeated_report_is_acked_and_applied_once() {
    let dir = tempfile::tempdir().unwrap();
    let daemon = daemon_with_agent(dir.path());
    let first = report(&daemon, "a1:7").await;
    assert!(first.get("error").is_none(), "{first}");
    assert_eq!(mark(&daemon, "a1"), 7);
    let again = report(&daemon, "a1:7").await;
    assert_eq!(again["result"], json!({"ack": "a1:7"}));
    // A lower seq is the same: acked and ignored.
    assert_eq!(
        report(&daemon, "a1:3").await["result"],
        json!({"ack": "a1:3"})
    );
    assert_eq!(mark(&daemon, "a1"), 7);
    // A seq above the Mark applies even when it skips, and a later one below is ignored.
    assert!(report(&daemon, "a1:9").await.get("error").is_none());
    assert_eq!(
        report(&daemon, "a1:8").await["result"],
        json!({"ack": "a1:8"})
    );
    assert_eq!(mark(&daemon, "a1"), 9);
}

#[tokio::test(flavor = "multi_thread")]
async fn a8473d_one_agents_write_does_not_block_the_other_agents_signal() {
    let dir = tempfile::tempdir().unwrap();
    let daemon = std::sync::Arc::new(daemon_with_agent(dir.path()));
    report(&daemon, "b2:7").await;
    let holder = rusqlite::Connection::open(daemon.data_dir.join("project.db")).unwrap();
    holder.execute_batch("BEGIN IMMEDIATE").unwrap();
    let first = tokio::spawn({
        let daemon = std::sync::Arc::clone(&daemon);
        async move { report(&daemon, "a1:8").await }
    });
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    let started = std::time::Instant::now();
    let reply = report(&daemon, "b2:7").await;
    assert_eq!(reply["result"], json!({"ack": "b2:7"}));
    assert!(
        started.elapsed() < std::time::Duration::from_secs(1),
        "B waited {:?} behind A",
        started.elapsed()
    );
    holder.execute_batch("COMMIT").unwrap();
    first.await.unwrap();
}

#[tokio::test]
async fn mc20_marks_are_per_agent() {
    let dir = tempfile::tempdir().unwrap();
    let daemon = daemon_with_agent(dir.path());
    report(&daemon, "a1:7").await;
    assert!(report(&daemon, "b2:3").await.get("error").is_none());
    assert_eq!((mark(&daemon, "a1"), mark(&daemon, "b2")), (7, 3));
}

#[tokio::test]
async fn ms2_a_restart_still_acks_a_report_it_applied() {
    let dir = tempfile::tempdir().unwrap();
    report(&daemon_with_agent(dir.path()), "a1:7").await;
    let restarted = daemon_with_agent(dir.path());
    assert_eq!(
        report(&restarted, "a1:7").await["result"],
        json!({"ack": "a1:7"})
    );
    assert_eq!(mark(&restarted, "a1"), 7);
}

#[tokio::test]
async fn ms2_the_mark_is_read_once_per_agent_and_written_on_advance() {
    let dir = tempfile::tempdir().unwrap();
    let daemon = daemon_with_agent(dir.path());
    let path = daemon.data_dir.join("project.db");
    let opens = || {
        crate::data::OPENS
            .lock()
            .get(&path)
            .copied()
            .unwrap_or_default()
    };
    for n in 1..=100 {
        let reply = report(&daemon, &format!("a1:{n}")).await;
        assert!(reply.get("error").is_none(), "{reply}");
    }
    // One read on the first report, then one write for each of the 100 applied.
    assert_eq!(opens(), 101);
    assert_eq!(mark(&daemon, "a1"), 100);
    assert_eq!(
        report(&daemon, "a1:100").await["result"],
        json!({"ack": "a1:100"})
    );
    assert_eq!(opens(), 101);
}

#[tokio::test]
async fn mc20_a_failed_apply_does_not_advance_the_mark() {
    let dir = tempfile::tempdir().unwrap();
    let daemon = daemon_in(dir.path());
    // Agent "nobody" is not on the Rail, so the apply errors.
    let failed = ask(
        &daemon,
        &json!({"jsonrpc":"2.0","id":1,"method":"agent.signal","params":{
            "id":"nobody","attempt":"1","payload":{},"report":"nobody:4"}})
        .to_string(),
    )
    .await;
    assert!(failed.get("error").is_some(), "{failed}");
    assert_eq!(mark(&daemon, "nobody"), 0);
}

/// MC20b: a Mark write that cannot finish, as a death between the apply and the Mark leaves it.
const MARK_WRITE_FAILS: &str = "CREATE TRIGGER mc20b_full BEFORE INSERT ON report_marks BEGIN SELECT RAISE(ABORT, 'disk full'); END";

fn announced(events: &mut rpc::Live) -> Vec<contracts::EventData> {
    std::iter::from_fn(|| events.try_recv().ok())
        .map(|event| event.data)
        .collect()
}

#[tokio::test]
async fn mc20b_a_failed_mark_write_does_not_double_the_effect() {
    let dir = tempfile::tempdir().unwrap();
    let daemon = daemon_with_agent(dir.path());
    let (mut events, _) = daemon.subscribe();
    let db = storage::connect(&daemon.data_dir).unwrap();
    let call = json!({"hook_event_name":"PreToolUse","tool_name":"Bash","tool_input":{"command":"ls"},"tool_use_id":"t1"});
    db.execute_batch(MARK_WRITE_FAILS).unwrap();
    assert!(
        report_of(&daemon, call.clone(), "a1:7")
            .await
            .get("error")
            .is_some()
    );
    assert_eq!(mark(&daemon, "a1"), 0);
    db.execute_batch("DROP TRIGGER mc20b_full").unwrap();
    assert!(
        announced(&mut events)
            .iter()
            .any(|event| matches!(event, contracts::EventData::AgentToolCall(_))),
        "the first apply announces the call"
    );
    assert!(
        report_of(&daemon, call.clone(), "a1:7")
            .await
            .get("error")
            .is_none()
    );
    assert!(
        announced(&mut events).is_empty(),
        "the retry announced again"
    );
    assert_eq!(mark(&daemon, "a1"), 7);
    assert_eq!(
        report_of(&daemon, call, "a1:7").await["result"],
        json!({"ack": "a1:7"})
    );
}

#[tokio::test]
async fn mc20b_a_death_after_the_effect_does_not_double_it() {
    const SESSION: &str = "5b0c6a52-3e9e-4a43-9a5d-1d7d2d1f6f10";
    let dir = tempfile::tempdir().unwrap();
    let daemon = daemon_with_agent(dir.path());
    let db = storage::connect(&daemon.data_dir).unwrap();
    let saved = || {
        db.query_row(
            "SELECT conversation_id FROM nodes WHERE id = 1",
            [],
            |row| row.get::<_, Option<String>>(0),
        )
        .unwrap()
    };
    let start = json!({"hook_event_name":"SessionStart","source":"startup","session_id":SESSION});
    db.execute_batch(MARK_WRITE_FAILS).unwrap();
    assert!(
        report_of(&daemon, start.clone(), "a1:7")
            .await
            .get("error")
            .is_some()
    );
    assert_eq!(saved().as_deref(), Some(SESSION));
    drop(daemon);
    db.execute_batch("DROP TRIGGER mc20b_full").unwrap();
    let restarted = daemon_with_agent(dir.path());
    let (mut events, _) = restarted.subscribe();
    assert!(
        report_of(&restarted, start.clone(), "a1:7")
            .await
            .get("error")
            .is_none()
    );
    assert_eq!(
        (
            saved().as_deref(),
            announced(&mut events).len(),
            mark(&restarted, "a1")
        ),
        (Some(SESSION), 0, 7)
    );
    assert_eq!(
        report_of(&restarted, start, "a1:7").await["result"],
        json!({"ack": "a1:7"})
    );
}
