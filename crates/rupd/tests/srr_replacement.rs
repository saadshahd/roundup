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

use child_run::{BOUND, Run};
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

async fn ended_with_order(run: &Run, name: &str, ask: &str, done: String) -> String {
    let id = run
        .user
        .request(
            "agent.spawn",
            json!({"name":name,"cwd":run.dir.path(),"parent":null,"pin":{"facts":["one","two"],"draft":"d"},
                "order":{"kind":"work","ask":ask,"done":done,"limits":[]}}),
        )
        .await
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    run.user
        .request("agent.stop", json!({"id": id}))
        .await
        .unwrap();
    run.user
        .request(
            "pad.create",
            json!({"name": format!("note-{id}"), "text": "Next step: finish"}),
        )
        .await
        .unwrap();
    id
}

async fn first_body(run: &Run, id: &str) -> String {
    let received = run.dir.path().join(format!("received-{id}.jsonl"));
    tokio::time::timeout(BOUND, async {
        loop {
            if let Ok(text) = std::fs::read_to_string(&received)
                && let Some(line) = text.lines().next()
            {
                let frame: Value = serde_json::from_str(line).unwrap();
                let content = frame["message"]["content"].as_str().unwrap();
                let inner = content.split_once(">\n").unwrap().1;
                return inner
                    .rsplit_once("\n</cross-session-message>")
                    .map_or(inner, |(body, _)| body)
                    .to_owned();
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("the replacement's first prompt is delivered")
}

#[tokio::test]
async fn srr2_a_replacement_with_a_long_order_and_a_full_context_is_delivered() {
    let run = Run::start().await;
    let mut ended = Vec::new();
    for size in [200, 4000, 7500] {
        let a = ended_with_order(
            &run,
            &format!("long {size}"),
            &"w".repeat(200),
            "d".repeat(size),
        )
        .await;
        ended.push((size, a));
    }
    for n in 0..60 {
        run.user
            .request(
                "agent.spawn",
                json!({"name":format!("open {n}"),"cwd":run.dir.path(),"parent":null,
                    "order":{"kind":"work","ask":"keep open","limits":[]}}),
            )
            .await
            .unwrap();
    }
    for (size, a) in ended {
        let b = run
            .user
            .request("agent.pickUp", json!({"id": a}))
            .await
            .unwrap()["id"]
            .as_str()
            .unwrap()
            .to_owned();
        let body = first_body(&run, &b).await;
        assert!(body.len() <= 8192, "{size}: {}", body.len());
        assert!(body.contains(&"w".repeat(200)), "{size}");
    }
}

#[tokio::test]
async fn srr3_a_replacement_row_names_the_agent_it_continues() {
    let run = Run::start().await;
    let a = ended_with_order(&run, "sweep", "do it", "done".into()).await;
    let b = run
        .user
        .request("agent.pickUp", json!({"id": a}))
        .await
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let plain = run
        .user
        .request(
            "agent.spawn",
            json!({"cwd":run.dir.path(),"parent":null,
                "order":{"kind":"work","ask":"plain","limits":[]}}),
        )
        .await
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let nodes = tree(&run).await;
    let name = |id: &str| {
        nodes.iter().find(|n| n["id"] == id).unwrap()["name"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    assert_eq!(name(&b), "Continues sweep");
    assert!(!name(&plain).starts_with("Continues"));
    run.user
        .request("rail.rename", json!({"id": b, "name": "Mine"}))
        .await
        .unwrap();
    assert_eq!(name_of(&run, &b).await, "Mine");
}

async fn name_of(run: &Run, id: &str) -> String {
    tree(run).await.iter().find(|n| n["id"] == id).unwrap()["name"]
        .as_str()
        .unwrap()
        .to_owned()
}
