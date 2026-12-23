use std::sync::Arc;
use std::time::Duration;

use contracts::{EventData, Kind};
use rpc::{RpcError, code};
use serde_json::{Value, json};

use crate::common::{Fixture, GATED, hold_starts, release, until_file};

const TIMEOUT: Duration = Duration::from_secs(10);

async fn signal(f: &Fixture, id: &str, event: &str) -> Result<Value, RpcError> {
    let payload = json!({"hook_event_name": event, "tool_name": "Bash"});
    f.call(
        "agent.signal",
        json!({"id": id, "attempt": f.attempt(id).await, "payload": payload}),
    )
    .await
}

async fn next_kinds(events: &mut rpc::Live, n: usize) -> Vec<Kind> {
    let mut kinds = Vec::new();
    while kinds.len() < n {
        let event = tokio::time::timeout(TIMEOUT, events.recv())
            .await
            .expect("an agent.status in time")
            .unwrap();
        if let EventData::AgentStatus(status) = event.data {
            kinds.push(status.status.kind);
        }
    }
    kinds
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a14_signals_parked_while_starting_are_applied_in_arrival_order() {
    let f = Arc::new(Fixture::running("sleep 30"));
    let mut events = f.bus.subscribe();
    let config = hold_starts(&f);
    let spawning = {
        let f = Arc::clone(&f);
        tokio::spawn(async move { f.spawn(None, None).await })
    };
    let tree = f.until(|t| !t.is_empty()).await;
    let id = tree[0].id.clone();

    let replies = [
        signal(&f, &id, "PreToolUse").await,
        signal(&f, &id, "PermissionRequest").await,
        signal(&f, &id, "Stop").await,
    ];

    release(config).await;
    let node = spawning.await.unwrap().unwrap();
    assert_eq!(node.id, id);

    for reply in &replies {
        assert!(reply.is_ok(), "{reply:?}");
    }
    let kinds = next_kinds(&mut events, 3).await;
    assert_eq!(kinds, [Kind::Working, Kind::NeedsYou, Kind::Idle]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a14_a_parked_user_prompt_submit_still_names_the_agent() {
    let f = Arc::new(Fixture::running("sleep 30"));
    let config = hold_starts(&f);
    let spawning = {
        let f = Arc::clone(&f);
        tokio::spawn(async move { f.spawn(None, None).await })
    };
    let tree = f.until(|t| !t.is_empty()).await;
    let id = tree[0].id.clone();

    let payload = json!({"hook_event_name": "UserPromptSubmit", "prompt": "fix the build"});
    let parked = f
        .call(
            "agent.signal",
            json!({"id": id, "attempt": f.attempt(&id).await, "payload": payload}),
        )
        .await;

    release(config).await;
    let node = spawning.await.unwrap().unwrap();

    assert!(parked.is_ok(), "{parked:?}");
    let tree = f.tree().await;
    assert_eq!(
        tree.iter().find(|n| n.id == node.id).unwrap().name,
        "Fix Build"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a14_a_parked_session_start_still_sends_the_spawn_prompt() {
    let f = Arc::new(Fixture::running(GATED));
    let config = hold_starts(&f);
    let spawning = {
        let f = Arc::clone(&f);
        tokio::spawn(async move { f.spawn(None, Some("hello there")).await })
    };
    let tree = f.until(|t| !t.is_empty()).await;
    let id = tree[0].id.clone();

    let parked = signal(&f, &id, "SessionStart").await;

    release(config).await;
    spawning.await.unwrap().unwrap();
    until_file(&f.dir.path().join("ready")).await;

    assert!(parked.is_ok(), "{parked:?}");
    assert!(f.until_inbox(1).await[0].1.contains("hello there"));
}

#[tokio::test]
async fn a14_a_signal_for_an_id_that_was_never_spawned_is_still_not_found() {
    let f = Fixture::new();
    let err = signal(&f, "999", "Stop").await.unwrap_err();
    assert_eq!(err.code, code::NOT_FOUND);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[expect(clippy::disallowed_methods, reason = "LN11662 exception")]
async fn a14_a_failed_spawn_discards_the_signals_it_parked() {
    let f = Arc::new(Fixture::running("sleep 30"));
    let mut events = f.bus.subscribe();
    let config = hold_starts(&f);
    let spawning = {
        let f = Arc::clone(&f);
        tokio::spawn(async move { f.spawn(None, None).await })
    };
    let tree = f.until(|t| !t.is_empty()).await;
    let id = tree[0].id.clone();

    let parked = signal(&f, &id, "Stop").await;
    tokio::task::spawn_blocking({
        let config = config.clone();
        move || std::fs::write(config, "{ not json")
    })
    .await
    .unwrap()
    .unwrap();

    let err = spawning.await.unwrap().unwrap_err();

    assert_eq!(err.code, code::INTERNAL);
    assert!(f.tree().await.is_empty(), "a failed spawn leaves no Agent");
    assert!(parked.is_ok(), "{parked:?}");
    let err = signal(&f, &id, "Stop").await.unwrap_err();
    assert_eq!(
        err.code,
        code::NOT_FOUND,
        "nothing was parked for a later Agent to inherit at this id"
    );
    assert!(
        std::iter::from_fn(|| events.try_recv().ok())
            .all(|event| !matches!(event.data, EventData::AgentStatus(_))),
        "the discarded Signal's Status is never announced"
    );
}

const NOISY_OVERFLOW: &str = "ROUNDUP_TEST_NOISY_OVERFLOW";
const BOUND: usize = 8;
const CYCLE: [&str; 3] = ["PreToolUse", "PermissionRequest", "Stop"];

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn child_overflows_the_parked_signals() {
    if std::env::var_os(NOISY_OVERFLOW).is_none() {
        return;
    }
    crate::common::log_to_stderr();
    let f = Arc::new(Fixture::running("sleep 30"));
    let mut events = f.bus.subscribe();
    let config = hold_starts(&f);
    let spawning = {
        let f = Arc::clone(&f);
        tokio::spawn(async move { f.spawn(None, None).await })
    };
    let tree = f.until(|t| !t.is_empty()).await;
    let id = tree[0].id.clone();

    let mut replies = Vec::with_capacity(BOUND + 2);
    for i in 0..BOUND + 2 {
        replies.push(signal(&f, &id, CYCLE[i % CYCLE.len()]).await);
    }

    release(config).await;
    spawning.await.unwrap().unwrap();

    for reply in &replies {
        assert!(reply.is_ok(), "{reply:?}");
    }

    let kinds = tokio::time::timeout(Duration::from_secs(2), next_kinds(&mut events, BOUND))
        .await
        .unwrap_or_default();
    println!(
        "KINDS={}",
        kinds
            .iter()
            .map(|kind| format!("{kind:?}"))
            .collect::<Vec<_>>()
            .join(",")
    );
}

#[tokio::test]
async fn a14_past_the_bound_the_oldest_parked_signal_is_dropped_and_logged() {
    let out = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "parked_signal::child_overflows_the_parked_signals",
            "--nocapture",
        ])
        .env(NOISY_OVERFLOW, "1")
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{stderr}");

    let stdout = String::from_utf8_lossy(&out.stdout);
    let line = stdout
        .lines()
        .find_map(|line| line.strip_prefix("KINDS="))
        .unwrap_or_else(|| panic!("no KINDS= line in: {stdout}"));
    let kinds: Vec<&str> = line.split(',').collect();
    assert_eq!(
        kinds,
        [
            "Idle", "Working", "NeedsYou", "Idle", "Working", "NeedsYou", "Idle", "Working"
        ]
    );
    assert_eq!(
        stderr.matches("agents: dropping the oldest").count(),
        2,
        "{stderr}"
    );
}
