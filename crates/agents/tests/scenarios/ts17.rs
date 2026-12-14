use std::time::Duration;

use contracts::{Kind, Status};

use crate::common::{Fixture, status_of, until_holds};

const QUESTION: &str = "New MCP server found in this project: roundup-dev";
const PROMPT: &str = "╭────╮\\n│ ❯ │\\n╰────╯\\n";

fn idle_report() -> Status {
    Status {
        kind: Kind::Idle,
        label: String::new(),
        since: 1,
        finished: "0".into(),
        waiting: None,
    }
}

async fn spawned(script: &str) -> (Fixture, String, String) {
    let mut f = Fixture::running(script);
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
    (f, node.id.clone(), terminal)
}

#[tokio::test]
async fn ts17_a_pre_session_question_is_needs_you_until_answered() {
    let answered = tempfile::tempdir().unwrap().keep().join("answered");
    let script = format!(
        "printf '{QUESTION}\\n'\nwhile [ ! -f {a} ]; do sleep 0.1; done\nprintf '\\033[2J\\033[H{PROMPT}'\nsleep 60",
        a = answered.display()
    );
    let (f, id, terminal) = spawned(&script).await;

    let tree = f.until(|t| status_of(t, &id).kind == Kind::NeedsYou).await;
    let status = status_of(&tree, &id);
    assert_eq!(status.label, QUESTION);
    assert_eq!(
        status.waiting.as_ref().and_then(|w| w.ask.as_deref()),
        Some(QUESTION)
    );
    let asking = tree
        .iter()
        .filter(|n| n.status().is_some_and(|s| s.kind == Kind::NeedsYou))
        .count();
    assert_eq!(asking, 1);
    f.agents
        .observe_program_status(&terminal, idle_report(), None);
    assert_eq!(status_of(&f.tree().await, &id).kind, Kind::NeedsYou);
    assert!(f.inbox().is_empty());

    std::fs::write(&answered, "").unwrap();
    f.until(|t| status_of(t, &id).kind == Kind::Working).await;
    until_holds("the prompt is drawn", || {
        f.terminals
            .read_screen(&terminal, None)
            .is_ok_and(|s| s.lines.iter().any(|l| l.contains('❯')))
    })
    .await;
    f.agents
        .observe_program_status(&terminal, idle_report(), None);

    let inbox = f.until_inbox(1).await;
    assert!(inbox[0].1.contains("build it"), "{:?}", inbox[0].1);
}

#[tokio::test]
async fn ts17_a_start_without_a_question_never_shows_needs_you() {
    let (f, id, _) = spawned("printf 'Welcome to Claude Code\\n'\nsleep 60").await;

    tokio::time::sleep(Duration::from_millis(1500)).await;

    let tree = f.tree().await;
    let status = status_of(&tree, &id);
    assert_eq!(
        (status.kind, status.label.as_str()),
        (Kind::Working, "starting")
    );
}
