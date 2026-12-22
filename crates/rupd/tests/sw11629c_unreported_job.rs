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

async fn job_under_door(run: &Run) -> (String, String, Client) {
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
    let id = spawner
        .request(
            "agent.spawn",
            json!({"name":"job","parent":door,"cwd":run.dir.path(),"role":"job","prompt":"Do it.",
                "order":{"kind":"work","ask":"Do it.","limits":[]}}),
        )
        .await
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    (id, door, spawner)
}

async fn notes(run: &Run, prefix: &str) -> Vec<String> {
    tokio::time::timeout(std::time::Duration::from_secs(20), async {
        loop {
            let found: Vec<String> = run
                .user
                .request("message.list", json!({}))
                .await
                .unwrap()
                .as_array()
                .unwrap()
                .iter()
                .filter_map(|m| m["body"].as_str())
                .filter(|body| body.starts_with(prefix))
                .map(str::to_owned)
                .collect();
            if !found.is_empty() {
                return found;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("no {prefix} note"))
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
async fn sw11629c_a_job_with_no_report_is_kept_by_the_settle_clear_and_by_call_it_a_day() {
    let run = Run::start().await;
    let (job, door, spawner) = job_under_door(&run).await;
    let cleared = spawner
        .request(
            "workstream.clear_finished",
            json!({"id": door, "agents": [job]}),
        )
        .await
        .unwrap();
    assert_eq!(cleared["cleared"], json!([]), "{cleared}");
    assert_eq!(cleared["refused"][0]["reason"], "unreported", "{cleared}");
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
    let (job, door, _) = job_under_door(&run).await;
    run.user
        .request("rail.startDoor", json!({"id": door}))
        .await
        .unwrap();
    let attempt = node(&run, &job).await["attempt"].clone();
    run.user
        .request(
            "todo.create",
            json!({"title":"open one","owner":{"kind":"agent","id":job,"parent":door}}),
        )
        .await
        .unwrap();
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
    let note = notes(&run, "[ended]").await;
    assert!(
        note.iter()
            .any(|body| body.contains("resumable") && body.contains("agent_resume")),
        "{note:?}"
    );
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
