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

use idle::idle;
use serde_json::json;

#[tokio::test]
async fn ax11208c_agent_stop_on_an_ended_agent_answers_already_ended() {
    let run = child_run::Run::start().await;
    idle(&run).await;
    run.user
        .request("agent.stop", json!({"id":run.child}))
        .await
        .unwrap();
    let again = run
        .user
        .request("agent.stop", json!({"id":run.child}))
        .await
        .expect("a second stop succeeds");
    let text = again["already_ended"].as_str().expect("already ended");
    assert!(text.contains("already ended"), "{again}");
}

#[tokio::test]
async fn ax11208c_agent_stop_on_an_unknown_id_is_still_not_found() {
    let run = child_run::Run::start().await;
    let err = run
        .user
        .request("agent.stop", json!({"id":"999999"}))
        .await
        .unwrap_err();
    assert!(
        format!("{err:?}").contains("NOT_FOUND") || format!("{err}").contains("not found"),
        "{err:?}"
    );
}
