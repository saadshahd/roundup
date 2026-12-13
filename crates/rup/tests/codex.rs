//! CA2: a Codex Agent starts through the real Daemon on its own launch, with the fake `codex`
//! recording each launch's arguments and environment.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#![allow(dead_code)]

#[path = "e2e/daemon.rs"]
mod daemon;

use daemon::start;
use serde_json::{Value, json};

#[tokio::test]
async fn ca2_a_codex_agent_starts_through_the_daemon_on_its_own_launch() {
    let scratch = tempfile::tempdir().unwrap();
    let log = scratch.path().join("launches");
    let project = start(&[("FAKE_CODEX_LAUNCH_LOG", log.to_str().unwrap())]);
    let client = project.client().await;
    let cwd = project.dir.path().to_string_lossy().into_owned();
    let listed = client.request("models.list", Value::Null).await.unwrap();
    let offer = &listed["engines"][2];
    assert_eq!(offer["id"], "codex");
    let model = offer["models"][0]["id"].as_str().unwrap().to_owned();
    let effort = offer["efforts"][0]["id"].as_str().unwrap().to_owned();

    let node = client
        .request(
            "agent.spawn",
            json!({
                "cwd": cwd, "engine": "codex", "model": model, "effort": effort,
                "prompt": "fix it"
            }),
        )
        .await
        .unwrap();

    let launch: Value = daemon::poll_until("a recorded launch", async || {
        let text = std::fs::read_to_string(&log).unwrap_or_default();
        let line = text.lines().next()?;
        Some(serde_json::from_str(line).unwrap())
    })
    .await;
    let argv = launch["argv"].as_array().unwrap();
    assert_eq!(argv[0], "--cd");
    assert!(
        std::path::Path::new(argv[1].as_str().unwrap())
            .ends_with(std::path::Path::new(&cwd).file_name().unwrap())
    );
    assert!(argv.contains(&json!(format!("model={model}"))));
    assert!(argv.contains(&json!(format!("model_reasoning_effort={effort}"))));
    assert!(
        argv.iter()
            .filter_map(Value::as_str)
            .any(|arg| arg.starts_with("hooks.UserPromptSubmit=") && arg.contains("signal"))
    );
    assert_eq!(argv[argv.len() - 2..], [json!("--"), json!("fix it")]);
    assert_eq!(launch["env"]["ROUNDUP_AGENT_ID"], node["id"]);
    assert_eq!(launch["env"]["ROUNDUP_ATTEMPT"], "1");
    assert!(launch["env"]["CODEX_HOME"].is_null());
}

/// CA3: the Terminal's program status gives a Codex Agent its Kind, `needs-you` included, from the
/// OSC 7501 reports of a real codex 0.177.3 run that asked for a permission and was answered.
#[tokio::test]
async fn ca3_a_permission_ask_marks_the_row_needs_you_and_the_answer_clears_it() {
    let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../agents/src/codex/recorded/permission_prompt.json");
    let project = start(&[("FAKE_CODEX_REPLAY", fixture.to_str().unwrap())]);
    let seen = project
        .answer_replayed_prompt("codex", contracts::Kind::Done)
        .await;
    let kinds: Vec<_> = seen.iter().map(|(kind, _)| *kind).collect();
    assert_eq!(
        kinds,
        [
            contracts::Kind::Idle,
            contracts::Kind::Working,
            contracts::Kind::NeedsYou,
            contracts::Kind::Working,
            contracts::Kind::Done
        ]
    );
    assert_eq!(seen[2].1, "needs permission");
}
