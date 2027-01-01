use crate::daemon;
use daemon::Project;
use serde_json::{Value, json};

fn start(fake: &[(&str, &str)]) -> Project {
    daemon::start(&[&[daemon::FAKE_CODEX], fake].concat())
}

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

#[tokio::test]
async fn ca7_a_spawn_naming_the_configured_model_is_accepted() {
    let scratch = tempfile::tempdir().unwrap();
    let log = scratch.path().join("launches");
    std::fs::write(
        scratch.path().join("config.toml"),
        "model = \"gpt-6-astra\"\n",
    )
    .unwrap();
    let project = start(&[
        ("FAKE_CODEX_LAUNCH_LOG", log.to_str().unwrap()),
        ("CODEX_HOME", scratch.path().to_str().unwrap()),
    ]);
    let client = project.client().await;
    let listed = client.request("models.list", Value::Null).await.unwrap();
    assert_eq!(
        listed["engines"][2]["models"][0],
        json!({"id": "gpt-6-astra", "label": "gpt-6-astra"})
    );

    let cwd = project.dir.path().to_string_lossy().into_owned();
    client
        .request(
            "agent.spawn",
            json!({"cwd": cwd, "engine": "codex", "model": "gpt-6-astra"}),
        )
        .await
        .unwrap();

    let launch: Value = daemon::poll_until("a recorded launch", async || {
        let text = std::fs::read_to_string(&log).unwrap_or_default();
        Some(serde_json::from_str(text.lines().next()?).unwrap())
    })
    .await;
    assert!(
        launch["argv"]
            .as_array()
            .unwrap()
            .contains(&json!("model=gpt-6-astra"))
    );
}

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

#[tokio::test]
async fn ay36_a_prompt_to_a_starting_codex_agent_is_typed_once_when_it_reads_input() {
    let scratch = tempfile::tempdir().unwrap();
    let prompt_log = scratch.path().join("prompts");
    let reports = scratch.path().join("reports");
    std::fs::write(&reports, r#"[{"osc":"7501;state=idle:app=codex"}]"#).unwrap();
    let project = start(&[
        ("FAKE_CODEX_REPLAY", reports.to_str().unwrap()),
        ("FAKE_SLOW_TUI_PROMPT_LOG", prompt_log.to_str().unwrap()),
        ("FAKE_SLOW_TUI_DELAY_MS", "1500"),
    ]);
    let client = project.client().await;
    let cwd = project.dir.path().to_string_lossy().into_owned();
    let node = client
        .request(
            "agent.spawn",
            json!({"cwd": cwd, "engine": "codex", "prompt": null}),
        )
        .await
        .unwrap();
    let id = node["id"].as_str().unwrap().to_owned();

    // The fake starts no turn, so only what reached it is asserted.
    let answer = client
        .request("agent.prompt", json!({"id": id, "text": "the board notes"}))
        .await;

    let log = daemon::poll_until("the prompt typed", async || {
        let log = std::fs::read_to_string(&prompt_log).unwrap_or_default();
        log.contains("the board notes").then_some(log)
    })
    .await;
    assert_eq!(
        log.matches("the board notes").count(),
        1,
        "{log} {answer:?}"
    );
}
