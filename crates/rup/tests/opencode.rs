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
async fn oa2_an_opencode_agent_starts_through_the_daemon_on_its_own_launch() {
    let scratch = tempfile::tempdir().unwrap();
    let log = scratch.path().join("launches");
    let project = start(&[("FAKE_OPENCODE_LAUNCH_LOG", log.to_str().unwrap())]);
    let client = project.client().await;
    let cwd = project.dir.path().to_string_lossy().into_owned();
    let listed = client.request("models.list", Value::Null).await.unwrap();
    let model = listed["engines"][1]["models"][0]["id"]
        .as_str()
        .unwrap()
        .to_owned();

    let node = client
        .request(
            "agent.spawn",
            json!({"cwd": cwd, "engine": "opencode", "model": model, "prompt": "fix it"}),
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
    let project_dir = argv[0].as_str().unwrap();
    assert!(
        std::path::Path::new(project_dir)
            .ends_with(std::path::Path::new(&cwd).file_name().unwrap())
    );
    assert_eq!(
        argv[1..],
        [json!("--standalone"), json!("--prompt"), json!("fix it")]
    );
    assert_eq!(launch["env"]["ROUNDUP_AGENT_ID"], node["id"]);
    assert!(launch["env"]["OPENCODE_CONFIG_DIR"].is_null());
    let plugin = launch["config"]["plugin"][0].as_str().unwrap();
    assert!(plugin.ends_with(&format!("agents/{}.opencode", node["id"].as_str().unwrap())));
    assert_eq!(launch["config"]["model"], model);
    assert_eq!(
        launch["config"]["mcp"]["servers"]["roundup"]["enabled"],
        true
    );
}

#[tokio::test]
async fn oa3_a_permission_ask_marks_the_row_needs_you_and_the_answer_clears_it() {
    let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../agents/src/opencode/recorded/permission_prompt.json");
    let project = start(&[("FAKE_OPENCODE_REPLAY", fixture.to_str().unwrap())]);
    let seen = project
        .answer_replayed_prompt("opencode", contracts::Kind::Idle)
        .await;
    let mut kinds: Vec<_> = seen.iter().map(|(kind, _)| *kind).collect();
    kinds.dedup();
    assert_eq!(
        kinds,
        [
            contracts::Kind::Idle,
            contracts::Kind::Working,
            contracts::Kind::NeedsYou,
            contracts::Kind::Working,
            contracts::Kind::Idle
        ]
    );
    assert!(seen.iter().any(
        |(kind, label)| *kind == contracts::Kind::NeedsYou && label == "Permission needs input"
    ));
}

#[tokio::test]
async fn rc10262a_a_stopped_opencode_agent_prompt_names_why_it_cannot_resume() {
    let project = start(&[]);
    let client = project.client().await;
    let cwd = project.dir.path().to_string_lossy().into_owned();
    let coordinator = client
        .request("agent.spawn", json!({"cwd": cwd, "engine": "opencode"}))
        .await
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let agent = project.client().await;
    agent
        .request(
            "daemon.identify",
            json!({"actor": {"kind": "agent", "id": coordinator, "parent": null}}),
        )
        .await
        .unwrap();
    let node = agent
        .request(
            "agent.spawn",
            json!({"cwd": cwd, "engine": "opencode", "parent": coordinator, "role": "job"}),
        )
        .await
        .unwrap();
    let id = node["id"].as_str().unwrap().to_owned();
    client
        .request("agent.stop", json!({"id": id}))
        .await
        .unwrap();

    let err = agent
        .request("agent.prompt", json!({"id": id, "text": "again"}))
        .await
        .unwrap_err();
    let text = format!("{err:?}");
    assert!(text.contains("CONFLICT") || text.contains("-32"), "{text}");
    assert!(text.contains("OpenCode keeps no conversation"), "{text}");
    assert!(text.contains("agent.spawn"), "{text}");
    let tree = client.request("rail.tree", Value::Null).await.unwrap();
    assert!(
        tree.as_array()
            .unwrap()
            .iter()
            .any(|node| node["id"].as_str() == Some(id.as_str())),
        "{tree}"
    );
}

#[tokio::test]
async fn oa10_opencode_saves_session_and_resumes_through_the_daemon() {
    let scratch = tempfile::tempdir().unwrap();
    let log = scratch.path().join("launches");
    let project = start(&[("FAKE_OPENCODE_LAUNCH_LOG", log.to_str().unwrap())]);
    let client = project.client().await;
    let cwd = project.dir.path().to_string_lossy().into_owned();
    let read_launch = |index: usize| {
        let log = log.clone();
        async move {
            daemon::poll_until("a recorded OpenCode launch", async || {
                let text = std::fs::read_to_string(&log).unwrap_or_default();
                let line = text.lines().nth(index)?;
                Some(serde_json::from_str::<Value>(line).unwrap())
            })
            .await
        }
    };

    let node = client
        .request(
            "agent.spawn",
            json!({
                "cwd": cwd,
                "engine": "opencode",
                "permissionMode": "auto",
                "prompt": "fix it"
            }),
        )
        .await
        .unwrap();
    let id = node["id"].as_str().unwrap().to_owned();
    let attempt = node["attempt"].as_str().unwrap().to_owned();
    let first = read_launch(0).await;
    assert_eq!(
        first["argv"].as_array().unwrap()[1..],
        [
            json!("--standalone"),
            json!("--auto"),
            json!("--prompt"),
            json!("fix it")
        ]
    );

    let session = "ses_0123456789abcdef";
    client
        .request(
            "agent.signal",
            json!({
                "id": id,
                "attempt": attempt,
                "payload": {
                    "type": "chat.message",
                    "input": { "sessionID": session },
                    "output": {
                        "message": { "role": "user" },
                        "parts": [{ "type": "text", "text": "fix it" }]
                    }
                }
            }),
        )
        .await
        .unwrap();
    client
        .request("agent.stop", json!({"id": id}))
        .await
        .unwrap();

    let tree = client.request("rail.tree", Value::Null).await.unwrap();
    let stopped = tree
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["id"] == id)
        .unwrap();
    assert_eq!(stopped["can_resume"], true);

    let yolo = client
        .request("agent.resume", json!({"id": id, "mode": "yolo"}))
        .await
        .unwrap();
    assert_eq!(yolo["yolo"], true);
    assert!(yolo["terminal_id"].is_string());
    let second = read_launch(1).await;
    assert_eq!(
        second["argv"].as_array().unwrap()[1..],
        [json!("--standalone"), json!("--session"), json!(session)]
    );
    assert_eq!(second["config"]["permission"], "allow");

    let normal = client
        .request("agent.resume", json!({"id": id, "mode": "normal"}))
        .await
        .unwrap();
    assert_eq!(normal["yolo"], false);
    let third = read_launch(2).await;
    assert_eq!(
        third["argv"].as_array().unwrap()[1..],
        [json!("--standalone"), json!("--session"), json!(session)]
    );
    assert!(third["config"].get("permission").is_none());
}
