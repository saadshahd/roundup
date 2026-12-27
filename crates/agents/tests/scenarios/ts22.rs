use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};
use std::time::Duration;

use contracts::extension::StallCause;
use contracts::{Kind, Status};

use crate::common::{Fixture, status_of, until_holds};

const DIR: &str = "/private/var/folders/pl/T";
const QUESTION: &str = "Adding a new directory:\\n /private/var/folders/pl/T\\n\\nIs this a directory you created or one you trust?\\n";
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

async fn spawned(script: &str, now: Arc<AtomicI64>) -> (Fixture, String, String) {
    let mut f = Fixture::running(script);
    f.agents = f
        .agents
        .with_clock(move || now.load(Ordering::SeqCst))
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

fn answering(answered: &std::path::Path) -> String {
    format!(
        "printf '{QUESTION}'\nwhile [ ! -f {a} ]; do sleep 0.1; done\nprintf '\\033[2J\\033[H{PROMPT}'\nsleep 60",
        a = answered.display()
    )
}

#[tokio::test]
async fn ts22_the_add_directory_question_is_needs_you_naming_its_folder() {
    let answered = tempfile::tempdir().unwrap().keep().join("answered");
    let (f, id, terminal) = spawned(&answering(&answered), Arc::default()).await;

    let tree = f.until(|t| status_of(t, &id).kind == Kind::NeedsYou).await;
    assert_eq!(
        status_of(&tree, &id).label,
        format!("waiting on a trust prompt for {DIR}")
    );
    let asking = tree
        .iter()
        .filter(|n| n.status().is_some_and(|s| s.kind == Kind::NeedsYou))
        .count();
    assert_eq!(asking, 1);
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
async fn ts22_the_first_prompt_bound_does_not_run_while_the_question_stands() {
    let answered = tempfile::tempdir().unwrap().keep().join("answered");
    let now = Arc::new(AtomicI64::new(0));
    let (f, id, terminal) = spawned(&answering(&answered), Arc::clone(&now)).await;
    f.until(|t| status_of(t, &id).kind == Kind::NeedsYou).await;

    now.store(120_000, Ordering::SeqCst);
    tokio::time::sleep(Duration::from_millis(2500)).await;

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
    f.until_inbox(1).await;
}

fn stalls(f: &Fixture) -> Arc<std::sync::Mutex<Vec<(String, StallCause)>>> {
    let told = Arc::new(std::sync::Mutex::new(Vec::new()));
    let sink = Arc::clone(&told);
    f.agents.observe_stall(Arc::new(move |id, cause| {
        sink.lock().unwrap().push((id.to_owned(), cause));
    }));
    told
}

#[tokio::test]
async fn hu147_a_startup_question_at_the_bound_sends_asking_at_startup() {
    let answered = tempfile::tempdir().unwrap().keep().join("answered");
    let now = Arc::new(AtomicI64::new(0));
    let (f, id, _) = spawned(&answering(&answered), Arc::clone(&now)).await;
    let told = stalls(&f);
    f.until(|t| status_of(t, &id).kind == Kind::NeedsYou).await;

    now.store(120_000, Ordering::SeqCst);
    until_holds("asking-at-startup is told", || {
        !told.lock().unwrap().is_empty()
    })
    .await;
    assert_eq!(
        *told.lock().unwrap(),
        [(id.clone(), StallCause::AskingAtStartup)]
    );

    tokio::time::sleep(Duration::from_millis(2500)).await;
    assert_eq!(told.lock().unwrap().len(), 1, "told once while it stands");
    std::fs::write(&answered, "").unwrap();
}

#[tokio::test]
async fn hu147_no_question_at_the_bound_sends_never_started() {
    let now = Arc::new(AtomicI64::new(0));
    let (f, id, _) = spawned("sleep 60", Arc::clone(&now)).await;
    let told = stalls(&f);

    now.store(120_000, Ordering::SeqCst);
    until_holds("never-started is told", || !told.lock().unwrap().is_empty()).await;
    tokio::time::sleep(Duration::from_millis(2500)).await;
    assert_eq!(*told.lock().unwrap(), [(id, StallCause::NeverStarted)]);
}

#[tokio::test]
async fn hu147_the_bound_tells_one_stall() {
    let answered = tempfile::tempdir().unwrap().keep().join("answered");
    let now = Arc::new(AtomicI64::new(0));
    let (f, id, _) = spawned(&answering(&answered), Arc::clone(&now)).await;
    let told = stalls(&f);
    f.until(|t| status_of(t, &id).kind == Kind::NeedsYou).await;

    now.store(120_000, Ordering::SeqCst);
    until_holds("asking-at-startup is told", || {
        !told.lock().unwrap().is_empty()
    })
    .await;
    std::fs::write(&answered, "").unwrap();
    f.until(|t| status_of(t, &id).kind == Kind::Working).await;
    now.store(300_000, Ordering::SeqCst);
    tokio::time::sleep(Duration::from_millis(2500)).await;
    assert_eq!(
        told.lock()
            .unwrap()
            .iter()
            .filter(|(_, c)| *c == StallCause::AskingAtStartup)
            .count(),
        1,
        "what the Agent shows after the bound sends nothing more"
    );
}

#[tokio::test]
async fn ts22_a_directory_mention_is_not_a_question() {
    let (f, id, _) = spawned(
        "printf 'Adding a new directory is easy\\n/private/var  src\\n'\nsleep 60",
        Arc::default(),
    )
    .await;
    tokio::time::sleep(Duration::from_millis(1500)).await;
    let tree = f.tree().await;
    let status = status_of(&tree, &id);
    assert_eq!(
        (status.kind, status.label.as_str()),
        (Kind::Working, "starting")
    );
}

#[tokio::test]
async fn tw1_no_other_event_ends_an_open_trust_prompt() {
    let answered = tempfile::tempdir().unwrap().keep().join("answered");
    let now = Arc::new(AtomicI64::new(0));
    let titled = answered.with_file_name("titled");
    let script = answering(&answered).replacen(
        "while",
        &format!(
            "while [ ! -f {t} ]; do sleep 0.1; done\nprintf '\\033]0;✳ Working\\007'\nwhile",
            t = titled.display()
        ),
        1,
    );
    let (f, id, _) = spawned(&script, Arc::clone(&now)).await;
    let tree = f.until(|t| status_of(t, &id).kind == Kind::NeedsYou).await;
    let held = status_of(&tree, &id).clone();
    std::fs::write(&titled, "").unwrap();

    let attempt = f.attempt(&id).await;
    f.agents.deliver_for_test(&id).unwrap();
    for payload in [
        serde_json::json!({"hook_event_name":"SessionStart","source":"startup"}),
        serde_json::json!({"hook_event_name":"PreToolUse","tool_name":"Bash"}),
        serde_json::json!({"hook_event_name":"PostToolUse","tool_name":"Bash"}),
        serde_json::json!({"hook_event_name":"Stop"}),
        serde_json::json!({"hook_event_name":"SessionEnd"}),
    ] {
        f.call(
            "agent.signal",
            serde_json::json!({"id": id, "attempt": attempt, "payload": payload}),
        )
        .await
        .unwrap();
    }
    now.store(120_000, Ordering::SeqCst);
    tokio::time::sleep(Duration::from_millis(2500)).await;

    let after = status_of(&f.tree().await, &id).clone();
    assert_eq!(
        (after.kind, after.label, after.since),
        (held.kind, held.label, held.since)
    );
}

#[tokio::test]
async fn tw3_a_stopped_child_keeps_stopped_past_the_receipt_bound() {
    let answered = tempfile::tempdir().unwrap().keep().join("answered");
    let now = Arc::new(AtomicI64::new(0));
    let (f, id, _) = spawned(&answering(&answered), Arc::clone(&now)).await;
    f.until(|t| status_of(t, &id).kind == Kind::NeedsYou).await;

    f.call("agent.stop", serde_json::json!({"id": id}))
        .await
        .unwrap();
    now.store(120_000, Ordering::SeqCst);
    tokio::time::sleep(Duration::from_millis(2500)).await;

    let status = status_of(&f.tree().await, &id).clone();
    assert_eq!(
        (status.kind, status.label.as_str()),
        (Kind::Done, "stopped")
    );
    assert!(!f.agents.undelivered_prompts().contains_key(&id));
    assert!(f.inbox().is_empty());
}

#[tokio::test]
async fn tw3_an_unstopped_silent_child_still_reports_no_receipt() {
    let answered = tempfile::tempdir().unwrap().keep().join("answered");
    let now = Arc::new(AtomicI64::new(0));
    let (f, id, _) = spawned(&answering(&answered), Arc::clone(&now)).await;
    f.until(|t| status_of(t, &id).kind == Kind::NeedsYou).await;
    std::fs::write(&answered, "").unwrap();
    f.until(|t| status_of(t, &id).kind == Kind::Working).await;

    now.store(120_000, Ordering::SeqCst);
    until_holds("the receipt cause is recorded", || {
        f.agents.undelivered_prompts().contains_key(&id)
    })
    .await;
}
