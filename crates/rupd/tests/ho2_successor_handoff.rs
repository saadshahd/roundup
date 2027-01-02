use crate::child_run;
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
    run.terminal = node["terminal_id"].clone();
}

async fn listening_worker(run: &mut Run) {
    worker(run).await;
    let mut look = tokio::time::interval(std::time::Duration::from_millis(20));
    while !run.screen().await.contains("READY") {
        look.tick().await;
    }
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

async fn first_order(run: &Run, agent: &str) -> Value {
    let to = json!({"to": agent});
    let mut look = tokio::time::interval(std::time::Duration::from_millis(20));
    loop {
        let listed = run.user.request("message.list", &to).await.unwrap();
        if let Some(message) = listed.get(0) {
            return message.clone();
        }
        look.tick().await;
    }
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
    listening_worker(&mut run).await;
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
    listening_worker(&mut run).await;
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
async fn ho2a_an_unread_first_order_is_the_successors_order_and_no_reply() {
    let mut run = Run::start().await;
    let delay = run.dir.path().join("session-start-delay");
    std::fs::write(&delay, "60").unwrap();
    worker(&mut run).await;
    assert_eq!(first_order(&run, &run.child).await["status"], "pending");
    pend(&run, "note", "Use the blue picker").await;
    end_with_note(&run).await;
    std::fs::remove_file(delay).unwrap();
    let b = pick_up(&run).await;
    let read = first_order(&run, &b).await["body"].to_string();
    assert_eq!(read.matches("migrate the data").count(), 1, "{read}");
    assert_eq!(read.matches("Use the blue picker").count(), 1, "{read}");
}

#[tokio::test]
async fn ho2_no_successor_carries_nothing() {
    let mut run = Run::start().await;
    listening_worker(&mut run).await;
    let reply = pend(&run, "note", "unread reply").await;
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
    let message = listed
        .as_array()
        .unwrap()
        .iter()
        .find(|message| message["id"] == reply)
        .unwrap();
    assert_ne!(message["status"], "delivered", "{message}");
}
