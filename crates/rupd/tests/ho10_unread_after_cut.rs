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
use serde_json::json;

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

async fn end_with_note(run: &Run, text: &str) {
    run.user
        .request("agent.stop", json!({"id": run.child}))
        .await
        .unwrap();
    run.user
        .request(
            "pad.create",
            json!({"name": format!("note-{}", run.child), "text": text}),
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
async fn ho10_a_full_note_is_cut_before_the_unread_replies_are_added() {
    let mut run = Run::start().await;
    worker(&mut run).await;
    pend(&run, "note", "alpha answer").await;
    pend(&run, "note", "beta answer").await;
    let note = format!("Next step: carry on{}", "x".repeat(40 * 1024));
    end_with_note(&run, &note).await;
    let b = pick_up(&run).await;
    let p = prompt_of(&run, &b).await;
    let cut = p.find("The note is cut here").expect(&p);
    assert!(p.contains(&format!("note-{}", run.child)), "{p}");
    assert!(p.find("Next step: carry on") < Some(cut), "{p}");
    assert!(Some(cut) < p.find("alpha answer"), "{p}");
    assert!(p.find("alpha answer") < p.find("beta answer"), "{p}");
    assert_eq!(p.matches("The note is cut here").count(), 1, "{p}");
}

#[tokio::test]
async fn ho10_a_full_note_keeps_every_unread_reply_whole_beside_the_questions() {
    let mut run = Run::start().await;
    worker(&mut run).await;
    let asker = rpc::Client::connect(&run.daemon.socket).await.unwrap();
    asker
        .request(
            "daemon.identify",
            json!({"actor":{"kind":"agent","id":run.child}}),
        )
        .await
        .unwrap();
    let question = asker
        .request(
            "message.send",
            json!({"to":"child","kind":"question","body":"which table first"}),
        )
        .await
        .unwrap();
    let sessions = run.dir.path().join("config/sessions");
    if let Ok(entries) = std::fs::read_dir(sessions) {
        entries.for_each(|f| std::fs::remove_file(f.unwrap().path()).unwrap());
    }
    run.user
        .request(
            "message.send",
            json!({"to":run.child,"kind":"note","body":"orders table first, last word","replyTo":question["id"]}),
        )
        .await
        .unwrap();
    let note = format!("Next step: carry on{}", "x".repeat(40 * 1024));
    end_with_note(&run, &note).await;
    let b = pick_up(&run).await;
    let p = prompt_of(&run, &b).await;
    let reply = p.find("orders table first, last word").expect(&p);
    let cut = p.find("The note is cut here").expect(&p);
    assert!(cut < reply, "{p}");
    let pointer = p.find("older questions are left out").expect(&p);
    assert!(reply < pointer, "{p}");
    assert!(
        p[reply..pointer].starts_with("orders table first, last word"),
        "{p}"
    );
}
