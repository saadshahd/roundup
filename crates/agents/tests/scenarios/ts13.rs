use contracts::{Kind, Status};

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

async fn started_showing(screen: &str) -> (Fixture, String, String) {
    let f = Fixture::running(&format!("printf '{screen}'\nsleep 60"));
    let node = f.spawn(None, None).await.unwrap();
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

#[tokio::test]
async fn ts13_a_starting_agent_at_its_prompt_is_idle_and_takes_its_first_message() {
    let (f, id, terminal) = started_showing("╭────╮\\n│ ❯ │\\n╰────╯\\n").await;
    assert_eq!(status_of(&f.tree().await, &id).label, "starting");

    f.agents
        .observe_program_status(&terminal, idle_report(), None);

    assert_eq!(status_of(&f.tree().await, &id).kind, Kind::Idle);
}

#[tokio::test]
async fn ts13_a_starting_agent_at_a_dialog_keeps_its_message_pending() {
    let (f, id, terminal) = started_showing("Do you trust the files in this folder?\\n").await;

    f.agents
        .observe_program_status(&terminal, idle_report(), None);

    let tree = f.tree().await;
    let status = status_of(&tree, &id);
    assert_eq!(
        (status.kind, status.label.as_str()),
        (Kind::Working, "starting")
    );
}
