#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#[path = "support/child_run.rs"]
mod child_run;
#[path = "support/idle.rs"]
mod idle;
#[path = "support/rupd_harness.rs"]
mod rupd_harness;

use child_run::{BOUND, Run};
use rpc::Client;
use serde_json::{Value, json};

async fn sender(run: &Run) -> (Client, String) {
    let door = run
        .user
        .request(
            "agent.spawn",
            json!({"name":"door","cwd":run.dir.path(),"parent":null}),
        )
        .await
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let caller = Client::connect(&run.daemon.socket).await.unwrap();
    caller
        .request(
            "daemon.identify",
            json!({"actor":{"kind":"agent","id":door}}),
        )
        .await
        .unwrap();
    (caller, door)
}

async fn note_after_resume(run: &mut Run, door: &str, restart: bool) -> Value {
    if restart {
        let socket = run.daemon.socket.clone();
        let _ = run.daemon.child.kill();
        let _ = run.daemon.child.wait();
        let _ = std::fs::remove_file(&socket);
        run.daemon = child_run::launch(run.dir.path(), run.data.path());
        run.user = std::sync::Arc::new(Client::connect(&run.daemon.socket).await.unwrap());
    } else {
        run.user
            .request("agent.stop", json!({"id":run.child}))
            .await
            .unwrap();
    }
    tokio::time::timeout(BOUND, async {
        loop {
            let tree = run.user.request("rail.tree", ()).await.unwrap();
            if tree
                .as_array()
                .unwrap()
                .iter()
                .any(|node| node["id"] == run.child && node["can_resume"] == true)
            {
                break;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("the conversation is saved");
    tokio::time::timeout(BOUND, async {
        while run
            .user
            .request("agent.resume", json!({"id":run.child}))
            .await
            .is_err()
        {
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("the Job resumes once its conversation is saved");
    let node = run.user.request("rail.tree", ()).await.unwrap();
    let node = node
        .as_array()
        .unwrap()
        .iter()
        .find(|node| node["id"] == run.child)
        .unwrap()
        .clone();
    run.terminal = node["terminal_id"].clone();
    run.attempt = node["attempt"].clone();
    tokio::time::timeout(BOUND, async {
        while !run.screen().await.contains("READY") {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    idle::idle(run).await;
    let caller = Client::connect(&run.daemon.socket).await.unwrap();
    caller
        .request(
            "daemon.identify",
            json!({"actor":{"kind":"agent","id":door}}),
        )
        .await
        .unwrap();
    let sent = caller
        .request(
            "message.send",
            json!({"to":run.child,"kind":"note","body":"from the door"}),
        )
        .await
        .unwrap();
    run.user
        .request("message.get", json!({"id":sent["id"]}))
        .await
        .unwrap()
}

#[tokio::test]
async fn srr4_a_door_message_to_its_resumed_job_is_not_held_for_user_input() {
    let mut run = Run::start().await;
    run.user
        .request("agent.stop", json!({"id":run.child}))
        .await
        .unwrap();
    run.user
        .request("rail.remove", json!({"id":run.child}))
        .await
        .unwrap();
    let (caller, door) = sender(&run).await;
    let job = caller
        .request(
            "agent.spawn",
            json!({"name":"job","cwd":run.dir.path(),"parent":door,"role":"job",
                "order":{"kind":"work","ask":"build it","done":"built","limits":[]}}),
        )
        .await
        .unwrap();
    run.child = job["id"].as_str().unwrap().to_owned();
    run.terminal = job["terminal_id"].clone();
    run.attempt = job["attempt"].clone();
    tokio::time::timeout(BOUND, async {
        while !run.screen().await.contains("READY") {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    idle::idle(&run).await;
    let message = note_after_resume(&mut run, &door, true).await;
    let waiting = message["waiting"].as_str().unwrap_or_default();
    assert!(!waiting.contains("user's first input"), "{message}");
    tokio::time::timeout(BOUND, async {
        while !std::fs::read_to_string(run.dir.path().join(format!("received-{}.jsonl", run.child)))
            .is_ok_and(|text| text.contains("from the door"))
        {
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("the Job's inbox received the Door's note");
}

#[tokio::test]
async fn srr4_a_resumed_agent_with_no_order_and_no_input_holds_a_door_message_naming_the_user() {
    let mut run = Run::start().await;
    let (_caller, door) = sender(&run).await;
    idle::idle(&run).await;
    let message = note_after_resume(&mut run, &door, false).await;
    let reason = message["waiting"].as_str().unwrap_or_default();
    assert!(reason.contains("user's first input"), "{message}");
    assert!(
        reason.contains("only the user's input releases it"),
        "{reason}"
    );
}
