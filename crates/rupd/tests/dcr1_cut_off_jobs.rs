#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#[path = "support/in_process.rs"]
mod in_process;

use in_process::{HOLDS_ITS_TERMINAL, Served};

use serde_json::json;

#[tokio::test(flavor = "multi_thread")]
async fn dcr1_a_quit_marks_only_the_job_mid_turn_as_cut_off() {
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path();
    let first = Served::start(project, HOLDS_ITS_TERMINAL, || 1).await;
    let door = first.workstream("Ship").await;
    let spawner = first.as_agent(&door).await;
    let mut jobs = Vec::new();
    for name in ["mid-turn", "idle", "stopped"] {
        let node = spawner.request(
            "agent.spawn",
            json!({"name":name,"parent":door,"cwd":project,"role":"job","prompt":"Do it.","order":{"kind":"work","ask":"Do it.","limits":[]}}),
        )
        .await
        .unwrap();
        jobs.push(node["id"].as_str().unwrap().to_owned());
    }
    for (job, event) in [
        (&jobs[0], "UserPromptSubmit"),
        (&jobs[1], "UserPromptSubmit"),
        (&jobs[1], "Stop"),
    ] {
        first.signal(job, json!({"hook_event_name":event})).await;
    }
    first.call("agent.stop", json!({"id":jobs[2]})).await;

    first.daemon.stop_terminals().await.unwrap();
    first.server.abort();
    drop(first);

    let second = Served::start(project, HOLDS_ITS_TERMINAL, || 1).await;
    second
        .call(
            "daemon.identify",
            json!({"actor":{"kind":"agent","id":door,"parent":null}}),
        )
        .await;
    let cut = second
        .client
        .request("agent.resume", json!({"id":jobs[0]}))
        .await
        .err()
        .map(|err| err.to_string());
    assert!(
        cut.as_ref()
            .is_none_or(|err| !err.contains("only the user resumes it")),
        "{cut:?}"
    );
    second.stop().await;
}
