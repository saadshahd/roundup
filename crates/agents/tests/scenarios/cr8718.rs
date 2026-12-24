use contracts::{EventData, Kind};
use serde_json::json;

use crate::common::{Fixture, GATED, star, status_of, until_file};

pub(crate) const COUNT_LAUNCH: &str = "echo x >> \"$(dirname \"$0\")/launches.log\"; ";

pub(crate) fn launches(f: &Fixture) -> usize {
    std::fs::read_to_string(f.dir.path().join("launches.log"))
        .unwrap_or_default()
        .lines()
        .count()
}

pub(crate) fn typed(f: &Fixture) -> String {
    std::fs::read(f.dir.path().join("typed"))
        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
        .unwrap_or_default()
}

pub(crate) async fn signal(f: &Fixture, id: &str, event: &str) {
    let attempt = f.attempt(id).await;
    let payload = json!({"hook_event_name": event});
    f.call(
        "agent.signal",
        json!({"id": id, "attempt": attempt, "payload": payload}),
    )
    .await
    .unwrap();
}

pub(crate) async fn idle_agent() -> (Fixture, String) {
    let f = Fixture::running(&format!("{COUNT_LAUNCH}{GATED}"));
    f.terminals.keep_programs_across_restarts().unwrap();
    let node = f.spawn(None, None).await.unwrap();
    until_file(&f.dir.path().join("ready")).await;
    star(f.dir.path());
    signal(&f, &node.id, "SessionStart").await;
    f.until(|_| f.dir.path().join("typed").exists()).await;
    signal(&f, &node.id, "Stop").await;
    f.until(|tree| status_of(tree, &node.id).kind == Kind::Idle)
        .await;
    (f, node.base.id)
}

pub(crate) async fn terminal_of(f: &Fixture, id: &str) -> Option<String> {
    f.tree()
        .await
        .iter()
        .find(|n| n.id == id)
        .and_then(|n| n.terminal_id())
}

fn exits(f: &mut Fixture) -> usize {
    std::iter::from_fn(|| f.events.try_recv().ok())
        .filter(|event| matches!(event.data, EventData::TerminalExited(_)))
        .count()
}

pub(crate) async fn message(f: &Fixture, id: &str, text: &str) -> usize {
    let sending = f.call("agent.prompt", json!({"id": id, "text": text}));
    let submitted = async {
        f.until(|_| typed(f).contains(text)).await;
        signal(f, id, "UserPromptSubmit").await;
    };
    let (sent, ()) = tokio::join!(sending, submitted);
    sent.unwrap();
    typed(f).matches(text).count()
}

#[tokio::test]
async fn cr8718a_a_stream_end_with_the_program_still_listed_reattaches() {
    let (mut f, id) = idle_agent().await;
    let before = terminal_of(&f, &id).await;
    let attempt = f.attempt(&id).await;
    let launched = launches(&f);

    f.terminals.restart_core().await.unwrap();
    assert_eq!(message(&f, &id, "after the restart").await, 1);

    assert_eq!(exits(&mut f), 0, "the App hears of no exit");
    assert_eq!(terminal_of(&f, &id).await, before);
    assert_ne!(status_of(&f.tree().await, &id).kind, Kind::Done);
    assert_eq!(f.attempt(&id).await, attempt);
    assert_eq!(launches(&f), launched);
}

#[tokio::test]
async fn cr8718a_a_stream_end_with_the_program_gone_still_ends_the_run() {
    let (mut f, id) = idle_agent().await;
    let pid = f
        .terminals
        .program_pid(&terminal_of(&f, &id).await.unwrap())
        .unwrap();

    std::process::Command::new("kill")
        .args(["-9", &pid.to_string()])
        .status()
        .unwrap();

    let (end, _) = crate::a8473e::end_of(&mut f, &id).await;
    assert_eq!(end.ended_by, contracts::agent::EndedBy::HostDied);
}

#[tokio::test]
async fn cr8718b_a_core_restart_keeps_status_takes_a_message_and_offers_no_resume() {
    let (f, id) = idle_agent().await;
    let launched = launches(&f);

    f.terminals.restart_core().await.unwrap();
    assert_eq!(message(&f, &id, "after the restart").await, 1);

    let tree = f.tree().await;
    let node = tree.iter().find(|n| n.id == id).unwrap();
    assert_ne!(status_of(&tree, &id).kind, Kind::Done);
    assert!(node.resume().is_none(), "Resume is not offered");
    assert_eq!(launches(&f), launched);
    assert_eq!(launched, 1);
}

#[tokio::test]
async fn cr8718c_restart_core_keeps_live_agents_and_the_next_start_succeeds() {
    let (f, id) = idle_agent().await;

    f.terminals.refuse_saves().unwrap();
    let refused = f.spawn(None, None).await.unwrap_err().to_string();
    assert!(refused.contains("registry_unsaved"), "{refused}");

    f.terminals.restart_core().await.unwrap();
    assert_eq!(message(&f, &id, "after the restart").await, 1);
    let tree = f.tree().await;
    assert_ne!(status_of(&tree, &id).kind, Kind::Done);
    assert!(tree.iter().find(|n| n.id == id).unwrap().resume().is_none());

    f.spawn(None, None).await.unwrap();
    f.until(|_| launches(&f) == 2).await;
}
