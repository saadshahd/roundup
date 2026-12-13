#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#[path = "support/child_run.rs"]
mod child_run;
#[path = "support/rupd_harness.rs"]
mod rupd_harness;

use child_run::Run;
use rpc::Client;
use serde_json::json;

async fn as_agent(run: &Run, id: &str) -> Client {
    let agent = Client::connect(&run.daemon.socket).await.unwrap();
    agent
        .request(
            "daemon.identify",
            json!({"actor":{"kind":"agent","id":id,"parent":null}}),
        )
        .await
        .unwrap();
    agent
}

#[tokio::test]
async fn pu9_an_agent_can_create_note_ideas() {
    let run = Run::start().await;
    let agent = as_agent(&run, &run.child).await;
    agent
        .request("pad.create", json!({"name":"note-ideas","text":"x"}))
        .await
        .unwrap();
}

#[tokio::test]
async fn pu9_another_agent_still_cannot_write_a_rail_agents_note() {
    let mut run = Run::start().await;
    let owner = run.child.clone();
    run.spawn().await;
    let other = as_agent(&run, &run.child).await;
    let err = other
        .request(
            "pad.create",
            json!({"name":format!("note-{owner}"),"text":"x"}),
        )
        .await
        .unwrap_err();
    assert!(err.to_string().contains("pickup note"), "{err}");
}
