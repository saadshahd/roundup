#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#[path = "support/child_run.rs"]
mod child_run;
#[allow(dead_code)]
#[path = "support/door_terminals.rs"]
mod door_terminals;
#[path = "support/rupd_harness.rs"]
mod rupd_harness;

use child_run::Run;
use serde_json::{Value, json};

async fn tree(run: &Run) -> Vec<Value> {
    run.user
        .request("rail.tree", ())
        .await
        .unwrap()
        .as_array()
        .unwrap()
        .clone()
}

async fn prompt_of(run: &Run, id: &str) -> String {
    run.user
        .request("agent.spawnPrompt", json!({"id": id}))
        .await
        .unwrap()
        .to_string()
}

async fn worker(run: &mut Run) {
    let node = run
        .user
        .request(
            "agent.spawn",
            json!({"name":"worker","cwd":run.dir.path(),"parent":null,
                "order":{"kind":"work","title":"Migrate","ask":"migrate the data","done":"it is migrated","limits":[]}}),
        )
        .await
        .unwrap();
    run.child = node["id"].as_str().unwrap().to_owned();
}

async fn pend(run: &Run, kind: &str, body: &str) -> u64 {
    let sessions = run.dir.path().join("config/sessions");
    if let Ok(entries) = std::fs::read_dir(sessions) {
        entries.for_each(|f| std::fs::remove_file(f.unwrap().path()).unwrap());
    }
    let sent = run
        .user
        .request(
            "message.send",
            json!({"to":run.child,"kind":kind,"body":body}),
        )
        .await
        .unwrap();
    assert_eq!(sent["status"], "pending", "{sent}");
    sent["id"].as_u64().unwrap()
}

async fn end_with_note(run: &Run) {
    run.user
        .request("agent.stop", json!({"id": run.child}))
        .await
        .unwrap();
    run.user
        .request(
            "pad.create",
            json!({"name": format!("note-{}", run.child), "text": "Next step: carry on"}),
        )
        .await
        .unwrap();
}

async fn pick_up(run: &Run) -> String {
    let node = run
        .user
        .request("agent.pickUp", json!({"id": run.child}))
        .await
        .unwrap();
    node["id"].as_str().unwrap().to_owned()
}

#[tokio::test]
async fn ho2_a_pending_reply_rides_in_the_successors_first_prompt() {
    let mut run = Run::start().await;
    worker(&mut run).await;
    pend(&run, "note", "Use the blue picker").await;
    end_with_note(&run).await;
    let b = pick_up(&run).await;
    let p = prompt_of(&run, &b).await;
    assert!(p.contains("Next step: carry on"), "{p}");
    assert!(p.contains("never read"), "{p}");
    assert!(p.contains("Use the blue picker"), "{p}");
    assert!(
        p.find("Next step: carry on") < p.find("Use the blue picker"),
        "{p}"
    );
    let pad = run
        .user
        .request("pad.read", json!({"name": format!("note-{}", run.child)}))
        .await
        .unwrap();
    assert_eq!(pad["text"], "Next step: carry on");
}

#[tokio::test]
async fn ho2_only_undelivered_messages_are_carried_once_in_id_order() {
    let mut run = Run::start().await;
    worker(&mut run).await;
    pend(&run, "note", "alpha answer").await;
    pend(&run, "note", "beta answer").await;
    end_with_note(&run).await;
    let b = pick_up(&run).await;
    let p = prompt_of(&run, &b).await;
    assert_eq!(p.matches("alpha answer").count(), 1, "{p}");
    assert!(p.find("alpha answer") < p.find("beta answer"), "{p}");
    let again = run
        .user
        .request("agent.pickUp", json!({"id": run.child}))
        .await;
    assert!(again.is_err());
}

#[tokio::test]
async fn ho2_no_successor_carries_nothing() {
    let mut run = Run::start().await;
    worker(&mut run).await;
    pend(&run, "note", "unread reply").await;
    end_with_note(&run).await;
    let before = tree(&run).await.len();
    std::fs::remove_file(run.dir.path().join("claude")).unwrap();
    let failed = run
        .user
        .request("agent.pickUp", json!({"id": run.child}))
        .await;
    assert!(failed.is_err(), "the start fails");
    assert_eq!(tree(&run).await.len(), before, "no successor starts");
    let listed = run.user.request("message.list", json!({})).await.unwrap();
    let message = &listed.as_array().unwrap()[0];
    assert_ne!(message["status"], "delivered", "{message}");
}
