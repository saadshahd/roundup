use std::time::Duration;

use contracts::{Kind, Status};
use rpc::code;
use serde_json::json;

use crate::common::{Fixture, status_of, until_holds};

fn idle_report() -> Status {
    Status {
        kind: Kind::Idle,
        label: String::new(),
        since: 1,
        finished: "0".into(),
        waiting: None,
    }
}

async fn spawned_showing(screen: &str) -> (Fixture, String, String) {
    let mut f = Fixture::running(&format!("printf '{screen}'\nsleep 60"));
    f.agents = f
        .agents
        .with_channel_wait(true)
        .with_first_prompt_bound(Duration::from_secs(60));
    let node = f.spawn(None, Some("build it")).await.unwrap();
    let terminal = f
        .tree()
        .await
        .into_iter()
        .find(|n| n.id == node.id)
        .and_then(|n| n.terminal_id())
        .unwrap();
    until_holds("the screen is drawn", || {
        f.terminals
            .read_screen(&terminal, None)
            .is_ok_and(|s| s.lines.iter().any(|l| !l.trim().is_empty()))
    })
    .await;
    (f, node.id.clone(), terminal)
}

const PROMPT: &str = "╭────╮\\n│ ❯ │\\n╰────╯\\n";
const DIALOG: &str = "Do you trust the files in this folder?\\n";

#[tokio::test]
async fn ts14_a_spawned_agent_at_its_prompt_takes_its_first_prompt_without_signal_or_channel() {
    let (f, _, terminal) = spawned_showing(PROMPT).await;
    assert!(f.inbox().is_empty());

    f.agents
        .observe_program_status(&terminal, idle_report(), None);

    let inbox = f.until_inbox(1).await;
    assert!(inbox[0].1.contains("build it"), "{:?}", inbox[0].1);
}

#[tokio::test]
async fn ts14_a_spawned_agent_at_a_dialog_keeps_its_first_prompt_prepared() {
    let (f, _, terminal) = spawned_showing(DIALOG).await;

    f.agents
        .observe_program_status(&terminal, idle_report(), None);

    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(f.inbox().is_empty());
}

#[tokio::test]
async fn ts15_agent_prompt_is_accepted_at_an_idle_prompt_while_starting() {
    let (f, id, terminal) = spawned_showing(PROMPT).await;
    f.agents
        .observe_program_status(&terminal, idle_report(), None);
    assert_eq!(status_of(&f.tree().await, &id).kind, Kind::Idle);

    f.until_inbox(1).await;

    let mut refused = String::new();
    for _ in 0..50 {
        let call = f.call("agent.prompt", json!({"id": id, "text": "again"}));
        match tokio::time::timeout(Duration::from_millis(100), call).await {
            Err(_) | Ok(Ok(_)) => return,
            Ok(Err(err)) if err.code == code::BUSY => refused = err.message,
            Ok(Err(err)) => panic!("{}", err.message),
        }
        tokio::task::yield_now().await;
    }
    panic!("refused: {refused}");
}
