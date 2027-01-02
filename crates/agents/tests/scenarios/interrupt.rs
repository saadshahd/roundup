use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use contracts::{Actor, ActorKind, Kind};
use rpc::{Ctx, Module, RpcError, code};
use serde_json::{Value, json};

use crate::common::{Fixture, log_to_stderr, logged, status_of, until_file};

const ACKS: &str = "stty raw -echo; echo 1 > \"$(dirname \"$0\")/ready\"; \
    dd bs=1 count=1 > \"$(dirname \"$0\")/typed\" 2>/dev/null; \
    printf '\\033]0;\\342\\234\\263 Claude Code\\007'; \
    exec cat >> \"$(dirname \"$0\")/typed\"";
const SPINS: &str = "stty raw -echo; printf '\\033]0;\\342\\227\\220 Claude Code\\007'; \
    echo 1 > \"$(dirname \"$0\")/ready\"; \
    dd bs=1 count=1 > \"$(dirname \"$0\")/typed\" 2>/dev/null; \
    printf '\\033]0;\\342\\234\\263 Claude Code\\007'; \
    exec cat >> \"$(dirname \"$0\")/typed\"";
const REFUSED: &str = "stty raw -echo; echo 1 > \"$(dirname \"$0\")/ready\"; \
    dd bs=1 count=1 > \"$(dirname \"$0\")/typed\" 2>/dev/null; \
    printf '\\033]0;\\342\\234\\263 Claude Code\\007\\033]0;\\342\\227\\220 Claude Code\\007'; \
    exec sleep 30";
const IGNORES: &str = "stty raw -echo; echo 1 > \"$(dirname \"$0\")/ready\"; \
    cat > \"$(dirname \"$0\")/typed\"";
const LATE: &str = "stty raw -echo; echo 1 > \"$(dirname \"$0\")/ready\"; \
    while [ ! -f \"$(dirname \"$0\")/go\" ]; do sleep 0.05; done; \
    printf '\\033]0;\\342\\234\\263 Claude Code\\007'; exec sleep 30";
const QUIET: &str = "stty raw -echo; printf '\\342\\235\\257 '; echo 1 > \"$(dirname \"$0\")/ready\"; \
    dd bs=1 count=1 > \"$(dirname \"$0\")/typed\" 2>/dev/null; \
    exec cat >> \"$(dirname \"$0\")/typed\"";
const BUSY: &str = "stty raw -echo; printf '* Working (esc to interrupt)\\r\\n\\342\\235\\257 '; \
    echo 1 > \"$(dirname \"$0\")/ready\"; \
    dd bs=1 count=1 > \"$(dirname \"$0\")/typed\" 2>/dev/null; \
    exec cat >> \"$(dirname \"$0\")/typed\"";
const FOOTER: &str = "stty raw -echo; printf 'Interrupted\\r\\n\\342\\235\\257 \\r\\n  bypass permissions on (shift+tab to cycle)\\r\\n'; \
    echo 1 > \"$(dirname \"$0\")/ready\"; \
    dd bs=1 count=1 > \"$(dirname \"$0\")/typed\" 2>/dev/null; \
    exec cat >> \"$(dirname \"$0\")/typed\"";
const LATE_PROMPT: &str = "stty raw -echo; echo 1 > \"$(dirname \"$0\")/ready\"; \
    dd bs=1 count=1 > \"$(dirname \"$0\")/typed\" 2>/dev/null; \
    while [ ! -f \"$(dirname \"$0\")/go\" ]; do sleep 0.05; done; \
    printf '\\342\\235\\257 '; \
    exec cat >> \"$(dirname \"$0\")/typed\"";
const RULED: &str = "stty raw -echo; printf '\\342\\224\\200\\342\\224\\200\\342\\224\\200\\r\\n\\342\\235\\257 \\r\\n\\342\\224\\200\\342\\224\\200\\342\\224\\200\\r\\n'; \
    echo 1 > \"$(dirname \"$0\")/ready\"; \
    dd bs=1 count=1 > \"$(dirname \"$0\")/typed\" 2>/dev/null; \
    exec cat >> \"$(dirname \"$0\")/typed\"";
const BOUND: Duration = Duration::from_millis(400);

fn typed(f: &Fixture) -> PathBuf {
    f.dir.path().join("typed")
}

fn read(path: &Path) -> Vec<u8> {
    std::fs::read(path).unwrap_or_default()
}

async fn signal(f: &Fixture, id: &str, event: &str) {
    let payload = json!({"hook_event_name": event, "tool_name": "Bash"});
    let attempt = f.attempt(id).await;
    f.call(
        "agent.signal",
        json!({"id": id, "attempt": attempt, "payload": payload}),
    )
    .await
    .unwrap();
}

async fn working(script: &str, bound: Duration) -> (Arc<Fixture>, String) {
    let mut f = Fixture::running(script);
    f.agents = f.agents.with_clock(|| 0).with_interrupt_bound(bound);
    rusqlite::Connection::open(f.dir.path().join("agents.db")).unwrap()
        .execute_batch("DELETE FROM sqlite_sequence WHERE name = 'nodes'; INSERT INTO sqlite_sequence(name,seq) VALUES('nodes',7012)").unwrap();
    let f = Arc::new(f);
    let node = f.spawn(None, None).await.unwrap();
    until_file(&f.dir.path().join("ready")).await;
    signal(&f, &node.id, "UserPromptSubmit").await;
    (f, node.base.id)
}

fn interrupt(f: &Arc<Fixture>, id: &str) -> tokio::task::JoinHandle<Result<Value, RpcError>> {
    let (f, id) = (Arc::clone(f), id.to_owned());
    tokio::spawn(async move { f.call("agent.interrupt", json!({"id": id})).await })
}

#[tokio::test]
async fn h13_an_interrupt_writes_one_esc_and_returns_when_the_title_shows_the_star() {
    let (f, id) = working(ACKS, Duration::from_secs(30)).await;
    assert_eq!(status_of(&f.tree().await, &id).kind, Kind::Working);

    let reply = interrupt(&f, &id).await.unwrap().unwrap();
    assert_eq!(reply, Value::Null);
    assert_eq!(status_of(&f.tree().await, &id).kind, Kind::Idle);
    assert_eq!(read(&typed(&f)), b"\x1b");
}

#[tokio::test]
async fn h13_an_agent_that_is_not_working_is_not_running_and_no_byte_is_written() {
    let (f, id) = working(ACKS, BOUND).await;
    signal(&f, &id, "Stop").await;
    let err = interrupt(&f, &id).await.unwrap().unwrap_err();
    assert_eq!(err.code, code::NOT_RUNNING);

    let ended = Arc::new(Fixture::running("exit 0"));
    let node = ended.spawn(None, None).await.unwrap();
    ended
        .until(|tree| status_of(tree, &node.id).kind == Kind::Done)
        .await;
    let err = interrupt(&ended, &node.id).await.unwrap().unwrap_err();
    assert!(
        matches!(err.code, code::NOT_RUNNING | code::NOT_FOUND),
        "{err}"
    );

    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(read(&typed(&f)), b"");
}

#[tokio::test]
async fn h13_an_agent_may_not_interrupt_itself() {
    let (f, id) = working(ACKS, BOUND).await;
    let stranger = Ctx {
        actor: Actor {
            kind: ActorKind::Agent,
            id: id.clone(),
            parent: None,
        },
        ..f.ctx()
    };
    let err = f
        .agents
        .call(&stranger, "agent.interrupt", json!({"id": id}))
        .await
        .unwrap_err();
    assert_eq!(err.code, code::FORBIDDEN);
    assert_eq!(read(&typed(&f)), b"");
}

#[tokio::test]
async fn h17_a_lost_acknowledgement_is_not_acked_and_nothing_else_is_written() {
    let (f, id) = working(IGNORES, BOUND).await;
    f.call("rail.rename", json!({"id":id,"name":"sad"}))
        .await
        .unwrap();
    let err = interrupt(&f, &id).await.unwrap().unwrap_err();

    assert_eq!(err.code, code::NOT_ACKED);
    assert!(
        err.message.contains("sad") && !err.message.contains(&id),
        "{}",
        err.message
    );
    assert_eq!(status_of(&f.tree().await, &id).kind, Kind::Working);
    tokio::time::sleep(BOUND).await;
    assert_eq!(read(&typed(&f)), b"\x1b", "a second byte was written");
}

#[tokio::test]
async fn h17_a_later_star_is_still_folded_as_a2_says() {
    let (f, id) = working(LATE, BOUND).await;
    interrupt(&f, &id).await.unwrap().unwrap_err();
    assert_eq!(status_of(&f.tree().await, &id).kind, Kind::Working);

    std::fs::write(f.dir.path().join("go"), "").unwrap();
    f.until(|tree| status_of(tree, &id).kind == Kind::Idle)
        .await;
}

async fn asking(bound: Duration) -> (Arc<Fixture>, String) {
    asking_on(IGNORES, bound).await
}

async fn asking_on(script: &str, bound: Duration) -> (Arc<Fixture>, String) {
    let (f, id) = working(script, bound).await;
    let attempt = f.attempt(&id).await;
    let payload = json!({
        "hook_event_name": "PermissionRequest",
        "tool_name": "AskUserQuestion",
        "tool_input": {"questions": [{"question": "which?"}]},
    });
    f.call(
        "agent.signal",
        json!({"id": id, "attempt": attempt, "payload": payload}),
    )
    .await
    .unwrap();
    assert_eq!(status_of(&f.tree().await, &id).kind, Kind::NeedsYou);
    (f, id)
}

#[tokio::test]
async fn h4702a_a_question_kind_change_acknowledges_without_a_title_change() {
    for (event, kind) in [("Stop", Kind::Idle), ("PostToolUse", Kind::Working)] {
        let (f, id) = asking(Duration::from_secs(30)).await;
        let call = interrupt(&f, &id);
        until_file(&typed(&f)).await;
        assert_eq!(read(&typed(&f)), b"\x1b");
        let attempt = f.attempt(&id).await;
        let ended = json!({"hook_event_name": event, "tool_name": "AskUserQuestion"});
        f.call(
            "agent.signal",
            json!({"id": id, "attempt": attempt, "payload": ended}),
        )
        .await
        .unwrap();

        assert_eq!(call.await.unwrap().unwrap(), Value::Null);
        assert_eq!(status_of(&f.tree().await, &id).kind, kind);
        assert_eq!(read(&typed(&f)), b"\x1b");
    }
}

#[tokio::test]
async fn u8030h_the_spinner_after_a_refusal_acknowledges_the_interrupt() {
    let (f, id) = working(REFUSED, Duration::from_secs(30)).await;
    let attempt = f.attempt(&id).await;
    let ask = json!({"hook_event_name": "PermissionRequest", "tool_name": "Bash",
        "agent_id": "h1", "tool_input": {"command": "make"}});
    f.call(
        "agent.signal",
        json!({"id": id, "attempt": attempt, "payload": ask}),
    )
    .await
    .unwrap();
    assert_eq!(status_of(&f.tree().await, &id).kind, Kind::NeedsYou);

    interrupt(&f, &id).await.unwrap().unwrap();
    assert_eq!(status_of(&f.tree().await, &id).kind, Kind::Working);
}

#[tokio::test]
async fn h11892_approving_a_question_leaves_a_running_tool_call_running() {
    let (f, id) = working(IGNORES, Duration::from_secs(30)).await;
    signal(&f, &id, "PreToolUse").await;
    let attempt = f.attempt(&id).await;
    let ask = json!({
        "hook_event_name": "PermissionRequest",
        "tool_name": "AskUserQuestion",
        "tool_input": {"questions": [{"question": "which?"}]},
    });
    f.call(
        "agent.signal",
        json!({"id": id, "attempt": attempt, "payload": ask}),
    )
    .await
    .unwrap();
    assert_eq!(status_of(&f.tree().await, &id).kind, Kind::NeedsYou);

    let answered = json!({"hook_event_name": "PostToolUse", "tool_name": "AskUserQuestion", "tool_use_id": "question"});
    f.call(
        "agent.signal",
        json!({"id": id, "attempt": attempt, "payload": answered}),
    )
    .await
    .unwrap();

    let tree = f.tree().await;
    assert_ne!(status_of(&tree, &id).kind, Kind::NeedsYou);
    let call = tree
        .iter()
        .find(|n| n.id == id)
        .unwrap()
        .tool_call()
        .cloned();
    assert_eq!(
        call.unwrap().state,
        contracts::agent::ToolCallState::Running
    );
    assert!(read(&typed(&f)).is_empty());
}

#[tokio::test]
async fn h4702a_an_unobserved_question_outcome_remains_uncertain() {
    let (f, id) = asking(BOUND).await;
    let err = interrupt(&f, &id).await.unwrap().unwrap_err();

    assert_eq!(err.code, code::NOT_ACKED);
    assert!(err.message.contains("outcome uncertain"), "{}", err.message);
    assert_eq!(status_of(&f.tree().await, &id).kind, Kind::NeedsYou);
    tokio::time::sleep(BOUND).await;
    assert_eq!(read(&typed(&f)), b"\x1b", "a second byte was written");
}

async fn message_turn(script: &str) -> (Arc<Fixture>, String, Arc<std::sync::atomic::AtomicI64>) {
    use std::sync::atomic::{AtomicI64, Ordering};
    let now = Arc::new(AtomicI64::new(0));
    let mut f = Fixture::running(script);
    let clock = Arc::clone(&now);
    f.agents = f
        .agents
        .with_clock(move || clock.load(Ordering::SeqCst))
        .with_interrupt_bound(Duration::from_secs(30));
    let f = Arc::new(f);
    let node = f.spawn(None, None).await.unwrap();
    until_file(&f.dir.path().join("ready")).await;
    let id = node.base.id;
    signal(&f, &id, "UserPromptSubmit").await;
    signal(&f, &id, "Stop").await;
    assert_eq!(status_of(&f.tree().await, &id).kind, Kind::Idle);
    f.agents.deliver_for_test(&id).unwrap();
    assert_eq!(status_of(&f.tree().await, &id).kind, Kind::Working);
    signal(&f, &id, "PreToolUse").await;
    now.store(60_000, Ordering::SeqCst);
    (f, id, now)
}

#[tokio::test]
async fn h8790_an_interrupt_after_a_quiet_stretch_ends_the_turn_and_acknowledges() {
    let (f, id, _now) = message_turn(SPINS).await;
    let reply = interrupt(&f, &id).await.unwrap().unwrap();
    assert_eq!(reply, Value::Null);
    assert_eq!(status_of(&f.tree().await, &id).kind, Kind::Idle);
    assert_eq!(read(&typed(&f)), b"\x1b");
}

#[tokio::test]
async fn h8790_a_held_message_is_written_when_the_interrupt_ends_the_turn() {
    let (f, id, _now) = message_turn(SPINS).await;
    interrupt(&f, &id).await.unwrap().unwrap();
    assert_eq!(status_of(&f.tree().await, &id).kind, Kind::Idle);
    assert_eq!(read(&typed(&f)), b"\x1b");
    f.agents.deliver_for_test(&id).unwrap();
    assert_eq!(status_of(&f.tree().await, &id).kind, Kind::Working);
    assert_eq!(read(&typed(&f)), b"\x1b");
}

#[tokio::test]
async fn h11458_an_interrupt_during_an_open_tool_call_ends_the_turn_and_acknowledges() {
    let (f, id) = working(SPINS, BOUND).await;
    signal(&f, &id, "PreToolUse").await;
    let before = status_of(&f.tree().await, &id).finished.clone();
    let reply = interrupt(&f, &id).await.unwrap().unwrap();
    assert_eq!(reply, Value::Null);
    let tree = f.tree().await;
    let status = status_of(&tree, &id);
    assert_eq!(status.kind, Kind::Idle);
    assert_eq!(
        status.finished.parse::<u64>().unwrap(),
        before.parse::<u64>().unwrap() + 1
    );
    let call = tree
        .iter()
        .find(|n| n.id == id)
        .unwrap()
        .tool_call()
        .cloned();
    assert_eq!(call.unwrap().state, contracts::agent::ToolCallState::Failed);
    assert_eq!(read(&typed(&f)), b"\x1b");
}

#[tokio::test]
async fn h11458_a_star_without_an_interrupt_keeps_the_star_hold_with_an_open_tool_call() {
    let (f, id) = working(LATE, BOUND).await;
    signal(&f, &id, "PreToolUse").await;
    std::fs::write(f.dir.path().join("go"), b"").unwrap();
    tokio::time::sleep(BOUND).await;
    assert_eq!(status_of(&f.tree().await, &id).kind, Kind::Working);
    assert!(read(&typed(&f)).is_empty());
}

#[tokio::test]
async fn ax11208b_an_unconfirmed_interrupt_names_the_running_tool_call() {
    let (f, id) = working(IGNORES, BOUND).await;
    signal(&f, &id, "PreToolUse").await;
    let err = interrupt(&f, &id).await.unwrap().unwrap_err();

    assert_eq!(err.code, code::NOT_ACKED);
    assert!(
        err.message.contains("do not retry") && err.message.contains("Bash"),
        "{}",
        err.message
    );
    tokio::time::sleep(BOUND).await;
    assert_eq!(read(&typed(&f)), b"\x1b", "a second byte was written");
}

#[tokio::test]
async fn ax11208b_an_unconfirmed_interrupt_with_no_known_tool_call_says_so() {
    let (f, id) = working(IGNORES, BOUND).await;
    let err = interrupt(&f, &id).await.unwrap().unwrap_err();

    assert_eq!(err.code, code::NOT_ACKED);
    assert!(
        err.message.contains("no tool call is known"),
        "{}",
        err.message
    );
}

#[tokio::test]
async fn h11484_a_quiet_prompt_after_an_unacknowledged_interrupt_ends_the_turn() {
    let (f, id) = working(QUIET, BOUND).await;
    let before = status_of(&f.tree().await, &id).finished.clone();
    let reply = interrupt(&f, &id).await.unwrap().unwrap();
    assert_eq!(reply, Value::Null);
    let tree = f.tree().await;
    let status = status_of(&tree, &id);
    assert_eq!(status.kind, Kind::Idle);
    assert_eq!(
        status.finished.parse::<u64>().unwrap(),
        before.parse::<u64>().unwrap() + 1
    );
    f.agents.deliver_for_test(&id).unwrap();
    assert_eq!(status_of(&f.tree().await, &id).kind, Kind::Working);
    assert_eq!(read(&typed(&f)), b"\x1b");
}

#[tokio::test]
async fn h11484_a_screen_still_running_keeps_the_interrupt_uncertain() {
    let (f, id) = working(BUSY, BOUND).await;
    let err = interrupt(&f, &id).await.unwrap().unwrap_err();
    assert_eq!(err.code, code::NOT_ACKED);
    assert_eq!(status_of(&f.tree().await, &id).kind, Kind::Working);
    tokio::time::sleep(BOUND).await;
    assert_eq!(read(&typed(&f)), b"\x1b", "a second byte was written");
}

#[tokio::test]
async fn h11484_the_screen_read_leaves_a_question_open() {
    let (f, id) = asking_on(QUIET, BOUND).await;
    let err = interrupt(&f, &id).await.unwrap().unwrap_err();
    assert_eq!(err.code, code::NOT_ACKED);
    assert_eq!(status_of(&f.tree().await, &id).kind, Kind::NeedsYou);
}

#[tokio::test]
async fn h11501_a_quiet_prompt_resolves_the_interrupt_before_the_bound_ends() {
    let bound = Duration::from_secs(30);
    let (f, id) = working(QUIET, bound).await;
    let before = status_of(&f.tree().await, &id).finished.clone();
    let start = std::time::Instant::now();
    let reply = interrupt(&f, &id).await.unwrap().unwrap();
    assert!(start.elapsed() < bound / 10, "{:?}", start.elapsed());
    assert_eq!(reply, Value::Null);
    let tree = f.tree().await;
    let status = status_of(&tree, &id);
    assert_eq!(status.kind, Kind::Idle);
    assert_eq!(
        status.finished.parse::<u64>().unwrap(),
        before.parse::<u64>().unwrap() + 1
    );
    assert_eq!(read(&typed(&f)), b"\x1b");
}

#[tokio::test]
async fn h11501_a_running_screen_fails_not_acked_only_at_the_bound() {
    let (f, id) = working(BUSY, Duration::from_secs(2)).await;
    let call = interrupt(&f, &id);
    tokio::time::sleep(Duration::from_millis(1000)).await;
    assert!(!call.is_finished());
    let err = call.await.unwrap().unwrap_err();
    assert_eq!(err.code, code::NOT_ACKED);
    assert_eq!(status_of(&f.tree().await, &id).kind, Kind::Working);
    tokio::time::sleep(BOUND).await;
    assert_eq!(read(&typed(&f)), b"\x1b");
}

#[tokio::test]
async fn h11754_an_interrupted_screen_with_a_footer_is_a_quiet_prompt() {
    let (f, id) = working(FOOTER, BOUND).await;
    let before = status_of(&f.tree().await, &id).finished.clone();
    let reply = interrupt(&f, &id).await.unwrap().unwrap();
    assert_eq!(reply, Value::Null);
    let tree = f.tree().await;
    let status = status_of(&tree, &id);
    assert_eq!(status.kind, Kind::Idle);
    assert_eq!(
        status.finished.parse::<u64>().unwrap(),
        before.parse::<u64>().unwrap() + 1
    );
    assert_eq!(read(&typed(&f)), b"\x1b");
}

#[tokio::test]
async fn h11754_an_unacknowledged_interrupt_logs_the_screen_it_read() {
    log_to_stderr();
    let (f, id) = working(BUSY, BOUND).await;
    let err = interrupt(&f, &id).await.unwrap().unwrap_err();
    assert_eq!(err.code, code::NOT_ACKED);
    assert_eq!(status_of(&f.tree().await, &id).kind, Kind::Working);
    let line = logged()
        .into_iter()
        .find(|line| line.contains("the title did not change after the interrupt"))
        .unwrap();
    assert!(line.contains("esc to interrupt"), "{line}");
    tokio::time::sleep(BOUND).await;
    assert_eq!(read(&typed(&f)), b"\x1b");
}

fn call_of(tree: &[contracts::agent::RailNode], id: &str) -> Option<contracts::agent::ToolCall> {
    tree.iter()
        .find(|n| n.id == id)
        .unwrap()
        .tool_call()
        .cloned()
}

#[tokio::test]
async fn h11892_a_prompt_after_a_not_acked_interrupt_ends_the_turn_and_delivers_held_prompts() {
    let (f, id) = working(LATE_PROMPT, BOUND).await;
    signal(&f, &id, "PreToolUse").await;
    let before = status_of(&f.tree().await, &id).finished.clone();
    let err = interrupt(&f, &id).await.unwrap().unwrap_err();
    assert_eq!(err.code, code::NOT_ACKED);
    assert_eq!(status_of(&f.tree().await, &id).kind, Kind::Working);
    std::fs::write(f.dir.path().join("go"), b"").unwrap();
    let mut tick = tokio::time::interval(Duration::from_millis(50));
    for _ in 0..100 {
        tick.tick().await;
        if status_of(&f.tree().await, &id).kind == Kind::Idle {
            break;
        }
    }
    let tree = f.tree().await;
    let status = status_of(&tree, &id);
    assert_eq!(status.kind, Kind::Idle);
    assert_eq!(
        status.finished.parse::<u64>().unwrap(),
        before.parse::<u64>().unwrap() + 1
    );
    assert_eq!(
        call_of(&tree, &id).unwrap().state,
        contracts::agent::ToolCallState::Failed
    );
    f.agents.deliver_for_test(&id).unwrap();
    assert_eq!(status_of(&f.tree().await, &id).kind, Kind::Working);
    tokio::time::sleep(BOUND).await;
    assert_eq!(read(&typed(&f)), b"\x1b", "a second ESC was written");
}

#[tokio::test]
async fn h11892_a_tool_call_that_still_runs_keeps_the_agent_working() {
    let (f, id) = working(BUSY, BOUND).await;
    signal(&f, &id, "PreToolUse").await;
    let err = interrupt(&f, &id).await.unwrap().unwrap_err();
    assert_eq!(err.code, code::NOT_ACKED);
    tokio::time::sleep(BOUND * 3).await;
    let tree = f.tree().await;
    assert_eq!(status_of(&tree, &id).kind, Kind::Working);
    assert_eq!(
        call_of(&tree, &id).unwrap().state,
        contracts::agent::ToolCallState::Running
    );
    assert_eq!(read(&typed(&f)), b"\x1b");
}

#[tokio::test]
async fn h11892_the_late_prompt_read_needs_an_interrupt_mark_and_leaves_a_question_open() {
    let (f, id) = working(QUIET, BOUND).await;
    tokio::time::sleep(BOUND).await;
    assert_eq!(status_of(&f.tree().await, &id).kind, Kind::Working);
    assert!(read(&typed(&f)).is_empty());

    let (f, id) = asking_on(LATE_PROMPT, BOUND).await;
    let err = interrupt(&f, &id).await.unwrap().unwrap_err();
    assert_eq!(err.code, code::NOT_ACKED);
    std::fs::write(f.dir.path().join("go"), b"").unwrap();
    tokio::time::sleep(BOUND * 3).await;
    assert_eq!(status_of(&f.tree().await, &id).kind, Kind::NeedsYou);
}

#[tokio::test]
async fn h11892_an_elicitation_result_leaves_a_running_tool_call_running() {
    let (f, id) = working(QUIET, BOUND).await;
    signal(&f, &id, "PreToolUse").await;
    signal(&f, &id, "Elicitation").await;
    assert_eq!(status_of(&f.tree().await, &id).kind, Kind::NeedsYou);
    signal(&f, &id, "ElicitationResult").await;
    let tree = f.tree().await;
    assert_eq!(status_of(&tree, &id).kind, Kind::Working);
    assert_eq!(
        call_of(&tree, &id).unwrap().state,
        contracts::agent::ToolCallState::Running
    );
}

#[tokio::test]
async fn h12701_an_empty_prompt_between_rules_after_an_interrupt_ends_the_turn() {
    let (f, id) = working(RULED, BOUND).await;
    let before = status_of(&f.tree().await, &id).finished.clone();
    let reply = interrupt(&f, &id).await.unwrap().unwrap();
    assert_eq!(reply, Value::Null);
    let tree = f.tree().await;
    let status = status_of(&tree, &id);
    assert_eq!(status.kind, Kind::Idle);
    assert_eq!(
        status.finished.parse::<u64>().unwrap(),
        before.parse::<u64>().unwrap() + 1
    );
    f.agents.deliver_for_test(&id).unwrap();
    assert_eq!(status_of(&f.tree().await, &id).kind, Kind::Working);
    assert_eq!(read(&typed(&f)), b"\x1b");
}

#[tokio::test]
async fn h12701_an_interrupt_after_a_judged_stop_still_ends_on_a_quiet_prompt() {
    let (f, id) = working(RULED, BOUND).await;
    let attempt = f.attempt(&id).await;
    let payload = json!({
        "hook_event_name": "Stop",
        "last_assistant_message": "I changed the view. Which option should I take next?",
    });
    f.call(
        "agent.signal",
        json!({"id": id, "attempt": attempt, "payload": payload}),
    )
    .await
    .unwrap();
    assert_eq!(status_of(&f.tree().await, &id).kind, Kind::NeedsYou);
    let reply = interrupt(&f, &id).await.unwrap().unwrap();
    assert_eq!(reply, Value::Null);
    assert_eq!(status_of(&f.tree().await, &id).kind, Kind::Idle);
    assert_eq!(read(&typed(&f)), b"\x1b");
}

#[tokio::test]
async fn h12701_an_unacknowledged_interrupt_logs_why_the_screen_did_not_end_it() {
    log_to_stderr();
    let (f, id) = working(BUSY, BOUND).await;
    let err = interrupt(&f, &id).await.unwrap().unwrap_err();
    assert_eq!(err.code, code::NOT_ACKED);
    assert_eq!(status_of(&f.tree().await, &id).kind, Kind::Working);
    let line = logged()
        .into_iter()
        .find(|line| line.contains(&format!("{id}: the title did not change")))
        .expect("the unacknowledged interrupt was not logged");
    assert!(
        line.contains("kind: Working")
            && line.contains("interrupt mark: yes")
            && line.contains("quiet prompt: no"),
        "{line}"
    );
}

async fn delayed(script: &str, delay: Duration) -> (Arc<Fixture>, String) {
    let mut f = Fixture::running(script);
    f.agents = f
        .agents
        .with_clock(|| 0)
        .with_interrupt_bound(BOUND)
        .with_read_delay(delay);
    let f = Arc::new(f);
    let node = f.spawn(None, None).await.unwrap();
    until_file(&f.dir.path().join("ready")).await;
    signal(&f, &node.id, "UserPromptSubmit").await;
    (f, node.base.id)
}

#[tokio::test]
async fn h13345_a_screen_read_that_completes_after_the_bound_still_ends_the_turn() {
    let (f, id) = delayed(QUIET, BOUND + BOUND / 2).await;
    let before = status_of(&f.tree().await, &id).finished.clone();
    let reply = interrupt(&f, &id).await.unwrap().unwrap();
    assert_eq!(reply, Value::Null);
    let tree = f.tree().await;
    let status = status_of(&tree, &id);
    assert_eq!(status.kind, Kind::Idle);
    assert_eq!(
        status.finished.parse::<u64>().unwrap(),
        before.parse::<u64>().unwrap() + 1
    );
    assert_eq!(read(&typed(&f)), b"\x1b");
}

#[tokio::test]
async fn h13345_a_running_screen_is_not_extended_and_a_late_read_that_still_runs_fails() {
    let (f, id) = delayed(BUSY, Duration::ZERO).await;
    let start = std::time::Instant::now();
    let err = interrupt(&f, &id).await.unwrap().unwrap_err();
    assert_eq!(err.code, code::NOT_ACKED);
    assert!(start.elapsed() < BOUND + BOUND / 2, "{:?}", start.elapsed());
    assert_eq!(status_of(&f.tree().await, &id).kind, Kind::Working);

    let (f, id) = delayed(BUSY, BOUND + BOUND / 4).await;
    let start = std::time::Instant::now();
    let err = interrupt(&f, &id).await.unwrap().unwrap_err();
    assert_eq!(err.code, code::NOT_ACKED);
    assert!(
        start.elapsed() >= BOUND + BOUND / 4,
        "{:?}",
        start.elapsed()
    );
    assert_eq!(status_of(&f.tree().await, &id).kind, Kind::Working);

    let (f, id) = delayed(QUIET, BOUND * 5).await;
    let before = status_of(&f.tree().await, &id).finished.clone();
    let start = std::time::Instant::now();
    let err = interrupt(&f, &id).await.unwrap().unwrap_err();
    assert_eq!(err.code, code::NOT_ACKED);
    assert!(start.elapsed() < BOUND * 3, "{:?}", start.elapsed());
    let tree = f
        .until(|tree| status_of(tree, &id).kind == Kind::Idle)
        .await;
    assert_eq!(
        status_of(&tree, &id).finished.parse::<u64>().unwrap(),
        before.parse::<u64>().unwrap() + 1
    );
    tokio::time::sleep(BOUND).await;
    assert_eq!(read(&typed(&f)), b"\x1b");
}

#[tokio::test]
async fn h13345_an_unacknowledged_interrupt_logs_the_reads_it_completed() {
    log_to_stderr();
    let (f, id) = delayed(BUSY, BOUND + BOUND / 4).await;
    let err = interrupt(&f, &id).await.unwrap().unwrap_err();
    assert_eq!(err.code, code::NOT_ACKED);
    let line = logged()
        .into_iter()
        .find(|line| line.contains(&format!("{id}: the title did not change")))
        .unwrap();
    assert!(line.contains("reads completed: 1"), "{line}");
    assert!(line.contains("read pending at the bound: yes"), "{line}");
    assert!(line.contains("longest read wait: "), "{line}");
}

#[tokio::test]
async fn h13354_a_running_screen_read_in_time_is_not_extended_by_a_next_read() {
    let (f, id) = delayed(BUSY, BOUND * 3 / 5).await;
    let start = std::time::Instant::now();
    let err = interrupt(&f, &id).await.unwrap().unwrap_err();
    assert_eq!(err.code, code::NOT_ACKED);
    assert!(
        start.elapsed() < BOUND + BOUND / 10,
        "{:?}",
        start.elapsed()
    );
    assert_eq!(status_of(&f.tree().await, &id).kind, Kind::Working);
    tokio::time::sleep(BOUND).await;
    assert_eq!(read(&typed(&f)), b"\x1b");
}
