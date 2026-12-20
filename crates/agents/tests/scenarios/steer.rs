use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use contracts::{Actor, ActorKind, Kind};
use rpc::{Ctx, Module, RpcError, code};
use serde_json::{Value, json};

use crate::common::{Fixture, GATED, PATIENCE, star, status_of, until_file};

pub(crate) const RECORD: &str = GATED;
pub(crate) const BOUND: Duration = Duration::from_millis(400);

pub(crate) fn paste(text: &str) -> String {
    format!("{}\x1b[200~{text}\x1b[201~\r", agents::claude_code::LEAD_IN)
}

pub(crate) fn frozen(f: Fixture, bound: Duration) -> Fixture {
    let mut f = f;
    f.agents = f
        .agents
        .with_clock(|| 0)
        .with_steer_bound(bound)
        .with_receipt_bound(bound)
        .with_ready_bound(bound);
    f
}

pub(crate) async fn signal(f: &Fixture, id: &str, event: &str) {
    let payload = json!({"hook_event_name": event, "prompt": "typed by the user"});
    let attempt = f.attempt(id).await;
    f.call(
        "agent.signal",
        json!({"id": id, "attempt": attempt, "payload": payload}),
    )
    .await
    .unwrap();
}

pub(crate) fn typed(f: &Fixture) -> PathBuf {
    f.dir.path().join("typed")
}

pub(crate) fn read(path: &Path) -> String {
    std::fs::read(path)
        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
        .unwrap_or_default()
}

pub(crate) async fn until_typed(f: &Fixture, len: usize) -> String {
    let mut tick = tokio::time::interval(Duration::from_millis(20));
    for _ in 0..500 {
        let text = read(&typed(f));
        if text.len() >= len {
            return text;
        }
        tick.tick().await;
    }
    panic!("{len} bytes were never typed: {:?}", read(&typed(f)));
}

pub(crate) async fn start(f: &Fixture, id: &str) {
    signal(f, id, "SessionStart").await;
    let mut tick = tokio::time::interval(Duration::from_millis(20));
    while !typed(f).exists() {
        tick.tick().await;
    }
    signal(f, id, "Stop").await;
    f.until(|tree| status_of(tree, id).kind == Kind::Idle).await;
}

pub(crate) async fn idle(bound: Duration) -> (Arc<Fixture>, String) {
    idle_over(RECORD, bound).await
}

pub(crate) async fn idle_over(script: &str, bound: Duration) -> (Arc<Fixture>, String) {
    let f = Arc::new(frozen(Fixture::running(script), bound));
    let node = f.spawn(None, None).await.unwrap();
    until_file(&f.dir.path().join("ready")).await;
    star(f.dir.path());
    start(&f, &node.id).await;
    (f, node.base.id)
}

pub(crate) fn steer(
    f: &Arc<Fixture>,
    id: &str,
    text: &str,
) -> tokio::task::JoinHandle<Result<Value, RpcError>> {
    let (f, id, text) = (Arc::clone(f), id.to_owned(), text.to_owned());
    tokio::spawn(async move {
        f.call("agent.prompt", json!({"id": id, "text": text}))
            .await
    })
}

#[tokio::test]
async fn h11_a_steer_is_one_bracketed_paste_and_returns_when_the_agent_submits_it() {
    let (f, id) = idle(Duration::from_secs(30)).await;
    let call = steer(&f, &id, "run the tests");

    let text = paste("run the tests");
    assert_eq!(until_typed(&f, text.len()).await, text);
    assert!(!call.is_finished(), "returned before UserPromptSubmit");
    signal(&f, &id, "UserPromptSubmit").await;
    assert_eq!(call.await.unwrap().unwrap(), json!({}));
    assert_eq!(read(&typed(&f)), text);
}

#[tokio::test]
async fn h11_the_in_process_path_is_the_one_the_rpc_method_uses() {
    let (f, id) = idle(Duration::from_secs(30)).await;
    let waiting = {
        let (f, id) = (Arc::clone(&f), id.clone());
        tokio::spawn(async move { f.agents.prompt(&id, "hi").await })
    };
    until_typed(&f, paste("hi").len()).await;
    signal(&f, &id, "UserPromptSubmit").await;
    assert_eq!(waiting.await.unwrap(), Ok(()));
}

#[tokio::test]
async fn h11_text_cannot_close_the_paste_early() {
    let (f, id) = idle(Duration::from_secs(30)).await;
    let call = steer(&f, &id, "a\x1b[201~rm -rf b");
    let text = paste("a[201~rm -rf b");
    assert_eq!(until_typed(&f, text.len()).await, text);
    signal(&f, &id, "UserPromptSubmit").await;
    call.await.unwrap().unwrap();
}

#[tokio::test]
async fn h11_a_lost_submit_is_not_accepted_and_nothing_is_sent_again() {
    let (f, id) = idle(BOUND).await;
    f.call("rail.rename", json!({"id":id,"name":"sad"}))
        .await
        .unwrap();
    let call = steer(&f, &id, "hello");
    until_typed(&f, paste("hello").len()).await;
    signal(&f, &id, "SessionStart").await;
    signal(&f, &id, "PreToolUse").await;
    signal(&f, &id, "Stop").await;
    let err = call.await.unwrap().unwrap_err();

    assert_eq!(err.code, code::NOT_ACCEPTED);
    assert!(
        err.message.contains("sad") && !err.message.contains(&id),
        "{}",
        err.message
    );
    tokio::time::sleep(BOUND).await;
    assert_eq!(read(&typed(&f)), paste("hello"));
    assert_eq!(status_of(&f.tree().await, &id).kind, Kind::Idle);
}

#[tokio::test]
async fn h11_an_agent_that_is_not_idle_is_busy_and_nothing_is_written() {
    let f = Arc::new(frozen(Fixture::running(RECORD), BOUND));
    let node = f.spawn(None, None).await.unwrap();

    signal(&f, &node.id, "SessionStart").await;
    signal(&f, &node.id, "UserPromptSubmit").await;
    let err = steer(&f, &node.id, "mid-turn").await.unwrap().unwrap_err();
    assert_eq!(err.code, code::BUSY);
    assert!(err.message.contains("Working"), "{}", err.message);
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(read(&typed(&f)), "");
}

#[tokio::test]
async fn h11_a_second_steer_while_one_waits_is_busy() {
    let (f, id) = idle(Duration::from_secs(30)).await;
    let waiting = steer(&f, &id, "one");
    until_typed(&f, paste("one").len()).await;

    let err = steer(&f, &id, "two").await.unwrap().unwrap_err();
    assert_eq!(err.code, code::BUSY);
    signal(&f, &id, "UserPromptSubmit").await;
    waiting.await.unwrap().unwrap();
    assert_eq!(read(&typed(&f)), paste("one"));
}

#[tokio::test]
async fn h11_an_agent_that_is_gone_or_never_was_is_not_found() {
    let f = Arc::new(frozen(Fixture::running("exit 0"), BOUND));
    let node = f.spawn(None, None).await.unwrap();
    f.until(|tree| status_of(tree, &node.id).kind == Kind::Done)
        .await;

    for id in [node.id.as_str(), "999"] {
        let err = steer(&f, id, "hello").await.unwrap().unwrap_err();
        assert_eq!(err.code, code::NOT_FOUND, "{id}");
    }
}

#[tokio::test]
async fn h11_an_agent_that_ends_while_a_steer_waits_is_not_found() {
    let (f, id) = idle(Duration::from_secs(30)).await;
    let call = steer(&f, &id, "hello");
    until_typed(&f, paste("hello").len()).await;
    f.call("agent.stop", json!({"id": id})).await.unwrap();
    assert_eq!(call.await.unwrap().unwrap_err().code, code::NOT_FOUND);
}

#[tokio::test]
async fn ap3_an_agent_steer_is_typed_into_any_agent() {
    let f = Arc::new(frozen(Fixture::running(RECORD), Duration::from_secs(30)));
    let workstream = f.workstream("team", None).await;
    let child = f.spawn(Some(&workstream), None).await.unwrap();
    until_file(&f.dir.path().join("ready")).await;
    star(f.dir.path());
    start(&f, &child.id).await;

    let from = |kind, id: &str| Ctx {
        actor: Actor {
            kind,
            id: id.into(),
            parent: None,
        },
        ..f.ctx()
    };
    let params = json!({"id": child.id, "text": "go"});
    let err = f
        .agents
        .call(
            &from(ActorKind::Ext, &workstream),
            "agent.prompt",
            params.clone(),
        )
        .await
        .unwrap_err();
    assert_eq!(err.code, code::FORBIDDEN);
    assert_eq!(read(&typed(&f)), "");

    let stranger = from(ActorKind::Agent, "999");
    let call = {
        let f = Arc::clone(&f);
        tokio::spawn(async move { f.agents.call(&stranger, "agent.prompt", params).await })
    };
    until_typed(&f, paste("go").len()).await;
    signal(&f, &child.id, "UserPromptSubmit").await;
    call.await.unwrap().unwrap();
    assert!(f.inbox().is_empty());
    assert!(read(&typed(&f)).contains("go"));
}

#[tokio::test]
async fn ap3_an_agent_steer_of_a_finished_agent_resumes_it() {
    const CONVERSATION: &str = "11111111-1111-1111-1111-111111111111";
    let f = Fixture::running("sleep 30");
    let node = f.spawn(None, None).await.unwrap();
    let attempt = f.attempt(&node.id).await;
    let start = |source: &'static str| json!({"hook_event_name": "SessionStart", "session_id": CONVERSATION, "source": source});
    f.call(
        "agent.signal",
        json!({"id": node.id, "attempt": attempt, "payload": start("startup")}),
    )
    .await
    .unwrap();
    f.call("agent.stop", json!({"id": node.id})).await.unwrap();
    let f = Arc::new(f.reopen());
    let before = f.attempt(&node.id).await;
    let stranger = Ctx {
        actor: Actor {
            kind: ActorKind::Agent,
            id: "999".into(),
            parent: None,
        },
        ..f.ctx()
    };
    let call = {
        let (f, id) = (Arc::clone(&f), node.id.clone());
        tokio::spawn(async move {
            f.agents
                .call(&stranger, "agent.prompt", json!({"id": id, "text": "go"}))
                .await
        })
    };
    f.until(|tree| {
        tree.iter()
            .find(|n| n.id == node.id)
            .and_then(|n| n.attempt())
            != contracts::agent::Ordinal::parse(&before)
    })
    .await;
    assert_ne!(
        f.attempt(&node.id).await,
        before,
        "the finished Agent did not resume"
    );
    call.abort();
}

#[tokio::test]
async fn ap6_agent_prompt_to_a_needs_you_agent_types_nothing() {
    let (f, id) = idle(BOUND).await;
    let attempt = f.attempt(&id).await;
    let payload = json!({"hook_event_name": "PermissionRequest", "tool_name": "Bash"});
    f.call(
        "agent.signal",
        json!({"id": id, "attempt": attempt, "payload": payload}),
    )
    .await
    .unwrap();
    assert_eq!(status_of(&f.tree().await, &id).kind, Kind::NeedsYou);
    let stranger = Ctx {
        actor: Actor {
            kind: ActorKind::Agent,
            id: "999".into(),
            parent: None,
        },
        ..f.ctx()
    };
    let err = f
        .agents
        .call(&stranger, "agent.prompt", json!({"id": id, "text": "go"}))
        .await
        .unwrap_err();
    assert_eq!(err.code, code::FORBIDDEN);
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(read(&typed(&f)), "");
}

#[tokio::test]
async fn ap5_an_agent_may_call_each_user_setting() {
    let f = frozen(Fixture::running(RECORD), BOUND);
    let agent = Ctx {
        actor: Actor {
            kind: ActorKind::Agent,
            id: "999".into(),
            parent: None,
        },
        ..f.ctx()
    };
    let call = |method: &'static str, params: Value| {
        let (f, agent) = (&f, &agent);
        async move { f.agents.call(agent, method, params).await }
    };
    let mode = call("agent.createMode", json!({"name": "team", "prompt": "one"}))
        .await
        .unwrap();
    let mode_id = mode["id"].as_str().unwrap().to_owned();
    call(
        "agent.setModePrompt",
        json!({"id": mode_id, "prompt": "two"}),
    )
    .await
    .unwrap();
    let tree = f.tree().await;
    let node = tree.iter().find(|n| n.id == mode_id).unwrap();
    assert_eq!(node.mode_prompt().as_deref(), Some("two"));

    let owner = f.spawn(None, None).await.unwrap();
    let child = f.spawn_as(&owner.id, None).await.unwrap();
    let saved = call("agent.saveAsMode", json!({"id": child.id, "name": "saved"}))
        .await
        .unwrap();
    assert_eq!(saved["name"], "saved");
    let project = f
        .dir
        .path()
        .parent()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    call(
        "rail.setAlertLevel",
        json!({"project": project, "id": child.id, "level": "quiet"}),
    )
    .await
    .unwrap();
    assert!(
        serde_json::to_string(&f.tree().await)
            .unwrap()
            .contains("\"quiet\"")
    );
    let attempt = f.attempt(&owner.id).await;
    f.call(
        "agent.signal",
        json!({"id": owner.id, "attempt": attempt, "payload": {"hook_event_name": "SessionStart", "session_id": "11111111-1111-1111-1111-111111111111", "source": "startup"}}),
    )
    .await
    .unwrap();
    f.call("agent.stop", json!({"id": owner.id})).await.unwrap();
    let door = call("agent.makeWorkstream", json!({"id": owner.id}))
        .await
        .unwrap();
    assert_eq!(door["id"], owner.id);
    call("workstream.setAuto", json!({"id": owner.id, "auto": true}))
        .await
        .unwrap();
    let tree = f.tree().await;
    assert!(tree.iter().find(|n| n.id == owner.id).unwrap().auto());
}

#[tokio::test]
async fn a4452c_only_the_user_sets_the_mode_prompt() {
    let f = frozen(Fixture::running(RECORD), Duration::from_secs(30));
    let mode = f
        .call(
            "agent.createMode",
            json!({"name":"team","prompt":"Initial mode prompt"}),
        )
        .await
        .unwrap();
    let mode_id = mode["id"].as_str().unwrap().to_owned();
    let prompt = "  Review e\u{301} 🧭\nKeep spacing  ";
    let params = json!({"id": mode_id, "prompt": prompt});
    for kind in [ActorKind::Ext] {
        let ctx = Ctx {
            actor: Actor {
                kind,
                id: mode_id.clone(),
                parent: None,
            },
            ..f.ctx()
        };
        let err = f
            .agents
            .call(&ctx, "agent.setModePrompt", params.clone())
            .await
            .unwrap_err();
        assert_eq!(err.code, code::FORBIDDEN);
    }
    assert_eq!(
        f.tree()
            .await
            .iter()
            .find(|n| n.id == mode_id)
            .unwrap()
            .mode_prompt()
            .as_deref(),
        Some("Initial mode prompt")
    );
    f.call("agent.setModePrompt", params).await.unwrap();
    let f = f.reopen();
    let tree = f.tree().await;
    let node = tree.iter().find(|n| n.id == mode_id).unwrap();
    assert_eq!(node.name, "team");
    assert_eq!(node.mode_prompt().as_deref(), Some(prompt));
}

#[tokio::test]
async fn a4452a_spawn_and_door_start_write_no_user_input() {
    let f = frozen(Fixture::running(RECORD), Duration::from_secs(30));
    let node = f.spawn(None, Some("build it")).await.unwrap();
    until_file(&f.dir.path().join("ready")).await;
    signal(&f, &node.id, "SessionStart").await;
    star(f.dir.path());

    f.until(|tree| status_of(tree, &node.id).kind == Kind::Idle)
        .await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(read(&typed(&f)), "", "roundup typed into a new session");
    assert_eq!(status_of(&f.tree().await, &node.id).kind, Kind::Idle);
}

#[tokio::test]
async fn a4452a_coordination_text_reaches_the_inbox() {
    let f = frozen(Fixture::running(RECORD), Duration::from_secs(30));
    let node = f.spawn(None, Some("build it")).await.unwrap();
    until_file(&f.dir.path().join("ready")).await;
    assert!(
        f.inbox().is_empty(),
        "written before the first SessionStart"
    );

    signal(&f, &node.id, "SessionStart").await;
    let inbox = f.until_inbox(1).await;
    assert_eq!(inbox.len(), 1);
    assert_eq!(inbox[0].0, node.id);
    assert!(inbox[0].1.contains("build it"), "{:?}", inbox[0].1);
    signal(&f, &node.id, "Stop").await;
    signal(&f, &node.id, "SessionStart").await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(f.inbox().len(), 1);
    assert_eq!(read(&typed(&f)), "");
}

async fn first_delivery(f: &Fixture, id: &str) -> (String, Option<String>) {
    let read = f
        .call("agent.instructions", json!({"id": id}))
        .await
        .unwrap();
    let delivery = &read["deliveries"][0];
    (
        delivery["state"].as_str().unwrap().to_owned(),
        delivery["cause"].as_str().map(str::to_owned),
    )
}

async fn until_delivery(f: &Fixture, id: &str, state: &str) -> Option<String> {
    tokio::time::timeout(PATIENCE, async {
        loop {
            let (now, cause) = first_delivery(f, id).await;
            if now == state {
                return cause;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("the first delivery never became {state}"))
}

async fn past_the_bound() -> (Fixture, String) {
    let mut f = frozen(Fixture::running(RECORD), Duration::from_secs(30));
    f.agents = f.agents.with_first_prompt_bound(Duration::from_millis(100));
    let node = f.spawn(None, Some("build it")).await.unwrap();
    until_file(&f.dir.path().join("ready")).await;
    until_delivery(&f, &node.id, "uncertain").await;
    assert!(f.inbox().is_empty());
    let id = node.id.clone();
    (f, id)
}

async fn start_late(f: &Fixture, id: &str) {
    signal(f, id, "SessionStart").await;
    let inbox = f.until_inbox(1).await;
    assert!(inbox[0].1.contains("build it"), "{:?}", inbox[0].1);
    assert_eq!(until_delivery(f, id, "submitted").await, None);
}

#[tokio::test]
async fn u7946a_a_delivery_past_its_bound_leaves_prepared() {
    let mut f = frozen(Fixture::running(RECORD), Duration::from_secs(30));
    f.agents = f.agents.with_first_prompt_bound(Duration::from_millis(100));
    let node = f.spawn(None, Some("build it")).await.unwrap();
    until_file(&f.dir.path().join("ready")).await;
    assert_eq!(first_delivery(&f, &node.id).await.0, "prepared");
    let cause = until_delivery(&f, &node.id, "uncertain").await;
    assert!(cause.is_some_and(|cause| !cause.is_empty()));
}

#[tokio::test]
async fn u7946a_a_late_session_start_still_delivers_the_prompt_once() {
    let (f, id) = past_the_bound().await;
    start_late(&f, &id).await;
}

#[tokio::test]
async fn u7946c_a_delivery_past_its_bound_is_never_written_twice() {
    let (f, id) = past_the_bound().await;
    start_late(&f, &id).await;
    signal(&f, &id, "Stop").await;
    signal(&f, &id, "SessionStart").await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(f.inbox().len(), 1);
    assert_eq!(read(&typed(&f)), "");
}

#[tokio::test]
async fn h16_no_signal_text_reaches_the_terminal_and_only_one_function_writes_to_it() {
    let (f, id) = idle(BOUND).await;
    for event in ["UserPromptSubmit", "PermissionRequest", "Stop"] {
        signal(&f, &id, event).await;
    }
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(read(&typed(&f)), "", "a Signal became input");

    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut callers = vec![];
    for dir in ["agents/src", "rupd/src"] {
        collect(&root.join(dir), &mut callers);
    }
    assert_eq!(
        callers,
        [
            "agents/src/ending.rs: 1",
            "agents/src/printed_run.rs: 1",
            "agents/src/reach.rs: 2",
            "agents/src/steer.rs: 4",
            "src/phone/wire.rs: 1"
        ]
    );
}

fn collect(dir: &Path, found: &mut Vec<String>) {
    let mut entries: Vec<_> = std::fs::read_dir(dir).unwrap().flatten().collect();
    entries.sort_by_key(std::fs::DirEntry::path);
    for entry in entries {
        let path = entry.path();
        if path.is_dir() {
            if path.file_name().is_some_and(|name| name != "tests") {
                collect(&path, found);
            }
            continue;
        }
        if path.to_string_lossy().ends_with("_tests.rs") {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        let code = text.split("#[cfg(test)]").next().unwrap_or_default();
        let squeezed: String = code.chars().filter(|c| !c.is_whitespace()).collect();
        let count = [
            "terminals.write(",
            ".write_with(",
            ".write_user(",
            ".write_when_clear(",
        ]
        .iter()
        .map(|call| squeezed.matches(call).count())
        .sum::<usize>();
        if count > 0 {
            let name = path.strip_prefix(dir.parent().unwrap().parent().unwrap());
            found.push(format!("{}: {count}", name.unwrap().display()));
        }
    }
}

async fn h20_one_write(text: &str) {
    let (f, id) = idle(Duration::from_secs(30)).await;
    let call = steer(&f, &id, text);
    let sent = paste(text);
    assert_eq!(until_typed(&f, sent.len()).await, sent);
    let write = &sent[..];
    assert!(write.starts_with("Follow this instruction: \x1b[200~"));
    assert_eq!(write.matches("\x1b[200~").count(), 1);
    assert_eq!(write.matches('\r').count(), 1);
    signal(&f, &id, "UserPromptSubmit").await;
    call.await.unwrap().unwrap();
}

#[tokio::test]
async fn h20_four_line_steer_has_typed_lead_in() {
    h20_one_write("fix\n\nLimits:\n- edit no file").await;
}

#[tokio::test]
async fn h20_one_line_steer_has_typed_lead_in() {
    h20_one_write("run the tests").await;
}

#[tokio::test]
async fn b37_live_error_accepts_one_prompt_in_the_same_attempt() {
    let (f, id) = idle(Duration::from_secs(30)).await;
    let attempt = f.attempt(&id).await;
    signal(&f, &id, "UserPromptSubmit").await;
    signal(&f, &id, "StopFailure").await;
    assert_eq!(status_of(&f.tree().await, &id).kind, Kind::Error);
    let waiting = {
        let (f, id) = (Arc::clone(&f), id.clone());
        tokio::spawn(async move { f.agents.prompt(&id, "continue").await })
    };
    let expected = paste("continue");
    assert_eq!(until_typed(&f, expected.len()).await, expected);
    assert!(!waiting.is_finished());
    signal(&f, &id, "UserPromptSubmit").await;
    assert_eq!(waiting.await.unwrap(), Ok(()));
    assert_eq!(f.attempt(&id).await, attempt);
    assert_eq!(status_of(&f.tree().await, &id).kind, Kind::Working);
    assert_eq!(read(&typed(&f)), expected);
}

#[tokio::test]
async fn b37_live_error_refuses_concurrent_input() {
    let (f, id) = idle(Duration::from_secs(30)).await;
    signal(&f, &id, "UserPromptSubmit").await;
    signal(&f, &id, "StopFailure").await;
    let waiting = steer(&f, &id, "one");
    let expected = paste("one");
    until_typed(&f, expected.len()).await;
    assert_eq!(
        steer(&f, &id, "two").await.unwrap().unwrap_err().code,
        code::BUSY
    );
    signal(&f, &id, "UserPromptSubmit").await;
    waiting.await.unwrap().unwrap();
    assert_eq!(read(&typed(&f)), expected);
}

#[tokio::test]
async fn b37_live_error_owner_is_open_until_terminal_exit() {
    let (f, id) = idle(Duration::from_secs(30)).await;
    signal(&f, &id, "UserPromptSubmit").await;
    signal(&f, &id, "StopFailure").await;
    let terminal = f
        .tree()
        .await
        .into_iter()
        .find(|node| node.id == id)
        .unwrap()
        .terminal_id()
        .unwrap();
    f.terminals.kill(&terminal).await.unwrap();
    f.until(|tree| {
        status_of(tree, &id).kind == Kind::Error && status_of(tree, &id).label.starts_with("exited")
    })
    .await;
    assert!(matches!(
        f.agents.prompt(&id, "late").await,
        Err(agents::PromptError::NotFound { .. })
    ));
}

#[tokio::test]
async fn b6_first_steer_completion_refuses_a_failed_launch() {
    let f = Fixture::running(RECORD);
    std::fs::remove_file(f.dir.path().join("fake-claude")).unwrap();
    assert!(f.spawn(None, Some("build it")).await.is_err());
    assert!(f.tree().await.is_empty());
    assert_eq!(
        f.agents.first_steer_completion("1", "1").await,
        Err(agents::PromptError::NotFound {
            id: "1".into(),
            name: "an Agent that is gone".into()
        })
    );
}

#[tokio::test]
async fn b6_first_steer_completion_refuses_a_stale_attempt() {
    let f = Fixture::running(RECORD);
    let node = f.spawn(None, Some("build it")).await.unwrap();
    assert_eq!(
        f.agents.first_steer_completion(&node.id, "999").await,
        Err(agents::PromptError::NotFound {
            id: node.base.id,
            name: node.base.name
        })
    );
}

#[tokio::test]
async fn o2_a_spawn_without_prompt_or_order_types_nothing_and_holds_no_order() {
    let (f, id) = idle(BOUND).await;

    tokio::time::sleep(Duration::from_millis(200)).await;

    assert_eq!(read(&typed(&f)), "");
    let tree: Vec<contracts::agent::RailNode> = f.tree().await;
    assert_eq!(tree.iter().find(|node| node.id == id).unwrap().work(), None);
}

async fn named_idle() -> (Arc<Fixture>, String) {
    let f = Arc::new(frozen(Fixture::running(RECORD), BOUND));
    rusqlite::Connection::open(f.dir.path().join("agents.db")).unwrap()
        .execute_batch("DELETE FROM sqlite_sequence WHERE name = 'nodes'; INSERT INTO sqlite_sequence(name,seq) VALUES('nodes',7012)").unwrap();
    let node = f.spawn(None, None).await.unwrap();
    assert_eq!(node.id, "7013");
    until_file(&f.dir.path().join("ready")).await;
    star(f.dir.path());
    start(&f, &node.id).await;
    (f, node.base.id)
}

#[tokio::test]
async fn a2703a_prompt_failure_uses_renamed_rail_name() {
    let (f, id) = named_idle().await;
    for name in ["sad", "glad"] {
        f.call("rail.rename", json!({"id":id,"name":name}))
            .await
            .unwrap();
        let error = f.agents.prompt(&id, "hello").await.unwrap_err().to_string();
        assert_eq!(error, format!("{name} did not accept the prompt"));
    }
}

#[tokio::test]
async fn h11_a_user_slash_command_accepts_a_session_change_or_kind_transition() {
    for (command, payload) in [
        (
            "/compact",
            json!({"hook_event_name":"SessionStart", "session_id":"12345678-1234-4234-8234-123456789abc"}),
        ),
        (
            "/model",
            json!({"hook_event_name":"PreToolUse", "tool_name":"Read"}),
        ),
    ] {
        let (f, id) = idle(BOUND).await;
        let call = steer(&f, &id, command);
        let bytes = format!("\x1b[200~{command}\x1b[201~\r");
        assert_eq!(until_typed(&f, bytes.len()).await, bytes);
        let attempt = f.attempt(&id).await;
        f.call(
            "agent.signal",
            json!({"id":id,"attempt":attempt,"payload":payload}),
        )
        .await
        .unwrap();
        assert_eq!(call.await.unwrap().unwrap(), json!({}));
        assert_eq!(read(&typed(&f)), bytes);
    }
}

#[tokio::test]
async fn h11_a_slash_command_ignores_acceptance_before_its_write_or_from_another_attempt() {
    let (entered, mut entering) = tokio::sync::mpsc::unbounded_channel();
    let (release, released) = std::sync::mpsc::channel();
    let released = std::sync::Mutex::new(released);
    let mut f = frozen(Fixture::running(RECORD), BOUND);
    f.agents = f.agents.with_steer_effect(move |_| {
        entered.send(()).unwrap();
        released.lock().unwrap().recv().unwrap();
        Ok(())
    });
    let f = Arc::new(f);
    let node = f.spawn(None, None).await.unwrap();
    until_file(&f.dir.path().join("ready")).await;
    star(f.dir.path());
    start(&f, &node.id).await;
    let call = steer(&f, &node.id, "/clear");
    entering.recv().await.unwrap();
    signal(&f, &node.id, "UserPromptSubmit").await;
    signal(&f, &node.id, "SessionStart").await;
    assert!(read(&typed(&f)).is_empty());
    release.send(()).unwrap();
    let bytes = "\x1b[200~/clear\x1b[201~\r";
    assert_eq!(until_typed(&f, bytes.len()).await, bytes);
    signal(&f, &node.id, "Stop").await;
    let attempt = f.attempt(&node.id).await.parse::<u64>().unwrap() + 1;
    f.call("agent.signal", json!({"id":node.id,"attempt":attempt.to_string(),"payload":{"hook_event_name":"SessionStart"}})).await.unwrap();
    let error = call.await.unwrap().unwrap_err();
    assert_eq!(error.code, code::NOT_ACCEPTED);
    assert!(
        error.message.contains("did not accept the prompt") && !error.message.contains(&node.id)
    );
    assert_eq!(read(&typed(&f)), bytes);
}

fn verbatim(text: &str) -> String {
    format!("\x1b[200~{text}\x1b[201~\r")
}

async fn mode_prompt(
    text: &str,
) -> (
    Arc<Fixture>,
    String,
    tokio::task::JoinHandle<Result<(), RpcError>>,
) {
    let (f, id) = idle(BOUND).await;
    let attempt = f.attempt(&id).await.to_owned();
    let call = {
        let (f, id, text) = (Arc::clone(&f), id.clone(), text.to_owned());
        tokio::spawn(async move { f.agents.mode_prompt(&id, &attempt, &text).await })
    };
    until_typed(&f, verbatim(text).len()).await;
    (f, id, call)
}

#[tokio::test]
async fn a7498a_a_wait_before_typing_ends_as_a_known_failure() {
    let f = Arc::new(frozen(Fixture::running(RECORD), BOUND));
    let node = f.spawn(None, None).await.unwrap();
    let attempt = f.attempt(&node.id).await.to_owned();
    let err = f
        .agents
        .mode_prompt(&node.id, &attempt, "never typed")
        .await
        .unwrap_err();
    assert_ne!(err.code, code::UNKNOWN_OUTCOME, "{err}");
    assert_eq!(read(&typed(&f)), "");
}

#[tokio::test]
async fn a7498a_a_receipt_inside_the_first_window_writes_nothing_more() {
    let (f, id, call) = mode_prompt("audit the parser").await;
    tokio::time::sleep(BOUND / 2).await;
    signal(&f, &id, "UserPromptSubmit").await;
    call.await.unwrap().unwrap();
    tokio::time::sleep(BOUND).await;
    assert_eq!(read(&typed(&f)), verbatim("audit the parser"));
}

#[tokio::test]
async fn a7498a_one_enter_alone_lands_a_receipt_that_the_first_window_missed() {
    let (f, id, call) = mode_prompt("audit the parser").await;
    let held = verbatim("audit the parser");
    assert_eq!(until_typed(&f, held.len() + 1).await, format!("{held}\r"));
    signal(&f, &id, "UserPromptSubmit").await;
    call.await.unwrap().unwrap();
    assert_eq!(read(&typed(&f)), format!("{held}\r"));
}

#[tokio::test]
async fn a7498a_a_slash_prompt_is_accepted_by_a_session_change() {
    let (f, id, call) = mode_prompt("/clear").await;
    signal(&f, &id, "SessionStart").await;
    call.await.unwrap().unwrap();
    tokio::time::sleep(BOUND).await;
    assert_eq!(read(&typed(&f)), verbatim("/clear"));
}

#[tokio::test]
async fn a7498a_no_receipt_reports_unknown_naming_the_mode_after_one_enter() {
    let (f, id, call) = mode_prompt("audit the parser").await;
    f.call("rail.rename", json!({"id":id,"name":"team"}))
        .await
        .unwrap();
    let err = call.await.unwrap().unwrap_err();
    assert_eq!(err.code, code::UNKNOWN_OUTCOME);
    assert!(
        err.message.contains("team") && err.message.contains(&id),
        "{}",
        err.message
    );
    assert_eq!(
        read(&typed(&f)),
        format!("{}\r", verbatim("audit the parser"))
    );
}

#[tokio::test]
async fn a7498a_no_enter_is_written_to_a_working_agent() {
    let (f, id, call) = mode_prompt("audit the parser").await;
    signal(&f, &id, "PreToolUse").await;
    signal(&f, &id, "PermissionRequest").await;
    let err = call.await.unwrap().unwrap_err();
    assert_eq!(err.code, code::UNKNOWN_OUTCOME);
    assert_eq!(read(&typed(&f)), verbatim("audit the parser"));
}

#[tokio::test]
async fn u7951b_agent_prompt_after_the_bound_leaves_the_first_text_in_the_inbox_once() {
    let (f, id) = past_the_bound().await;
    let f = Arc::new(f);
    let _prompt = steer(&f, &id, "build it");
    start_late(&f, &id).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    let copies = f
        .inbox()
        .iter()
        .filter(|(_, body)| body.contains("build it"))
        .count();
    assert_eq!(copies, 1);
}

fn awaiting_channel(bound: Duration) -> Fixture {
    let mut f = frozen(Fixture::running(RECORD), Duration::from_secs(30));
    f.agents = f
        .agents
        .with_channel_wait(true)
        .with_first_prompt_bound(bound);
    f
}

async fn connect(f: &Fixture, id: &str) {
    let mut ctx = f.ctx();
    ctx.actor = Actor {
        kind: ActorKind::Agent,
        id: id.to_owned(),
        parent: None,
    };
    f.agents
        .call(&ctx, "agent.channelUp", json!({"id": id}))
        .await
        .unwrap();
}

#[tokio::test]
async fn a26b_the_first_prompt_waits_for_the_mcp_connection() {
    let f = awaiting_channel(Duration::from_secs(60));
    let id = f.spawn(None, Some("build it")).await.unwrap().id.clone();
    until_file(&f.dir.path().join("ready")).await;
    signal(&f, &id, "SessionStart").await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(f.inbox().is_empty(), "the prompt went before the server");
    connect(&f, &id).await;
    let inbox = f.until_inbox(1).await;
    assert!(inbox[0].1.contains("build it"), "{:?}", inbox[0].1);
}

#[tokio::test]
async fn a26b_a_connected_server_adds_no_wait() {
    let f = awaiting_channel(Duration::from_secs(60));
    let id = f.spawn(None, Some("build it")).await.unwrap().id.clone();
    until_file(&f.dir.path().join("ready")).await;
    connect(&f, &id).await;
    signal(&f, &id, "SessionStart").await;
    let inbox = f.until_inbox(1).await;
    assert!(inbox[0].1.contains("build it"), "{:?}", inbox[0].1);
}

#[tokio::test]
async fn a26b_no_connection_types_the_prompt_at_the_bound() {
    let f = awaiting_channel(Duration::from_millis(300));
    let id = f.spawn(None, Some("build it")).await.unwrap().id.clone();
    until_file(&f.dir.path().join("ready")).await;
    signal(&f, &id, "SessionStart").await;
    let inbox = f.until_inbox(1).await;
    assert!(inbox[0].1.contains("build it"), "{:?}", inbox[0].1);
    assert_ne!(first_delivery(&f, &id).await.0, "refused");
}
