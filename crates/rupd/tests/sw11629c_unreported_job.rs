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
use rpc::Client;
use serde_json::{Value, json};

async fn job(run: &Run) -> String {
    let door = run
        .user
        .request("rail.createWorkstream", json!({"name": "Ship"}))
        .await
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let spawner = Client::connect(&run.daemon.socket).await.unwrap();
    spawner
        .request(
            "daemon.identify",
            json!({"actor":{"kind":"agent","id":door,"parent":null}}),
        )
        .await
        .unwrap();
    spawner
        .request(
            "agent.spawn",
            json!({"name":"job","parent":door,"cwd":run.dir.path(),"role":"job","prompt":"Do it.",
                "order":{"kind":"work","ask":"Do it.","limits":[]}}),
        )
        .await
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned()
}

async fn node(run: &Run, id: &str) -> Value {
    let tree = run.user.request("rail.tree", ()).await.unwrap();
    tree.as_array()
        .unwrap()
        .iter()
        .find(|n| n["id"] == json!(id))
        .cloned()
        .unwrap_or(Value::Null)
}

#[tokio::test]
async fn sw11629c_a_job_with_no_report_is_kept_by_call_it_a_day() {
    let run = Run::start().await;
    let job = job(&run).await;
    let out = run
        .user
        .request("agent.callItADay", json!({"scope": "project"}))
        .await
        .unwrap();
    assert_eq!(out["asked"], json!([run.child]), "{out}");
    assert_eq!(
        out["kept"],
        json!([{"id": job, "reason": "unreported"}]),
        "{out}"
    );
    assert_ne!(node(&run, &job).await["status"]["kind"], "done");
}

#[tokio::test]
async fn sw11629c_a_job_that_ends_with_no_report_resumes_on_its_conversation() {
    let run = Run::start().await;
    let job = job(&run).await;
    let attempt = node(&run, &job).await["attempt"].clone();
    run.user
        .request(
            "agent.signal",
            json!({"id": job, "attempt": attempt, "payload": {
                "hook_event_name": "SessionStart",
                "session_id": "00000000-0000-4000-8000-000000000006",
                "source": "startup"}}),
        )
        .await
        .unwrap();
    run.user
        .request("agent.stop", json!({"id": job}))
        .await
        .unwrap();
    let ended = node(&run, &job).await;
    assert_ne!(ended, Value::Null, "the row stays");
    assert_eq!(ended["can_resume"], json!(true), "{ended}");
    let resumed = run
        .user
        .request("agent.resume", json!({"id": job}))
        .await
        .unwrap();
    assert_ne!(resumed["attempt"], ended["attempt"], "a new Attempt");
}
