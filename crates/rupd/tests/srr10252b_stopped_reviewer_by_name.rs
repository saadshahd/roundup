#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#[path = "support/rupd_harness.rs"]
mod rupd_harness;

use std::path::Path;
use std::time::{Duration, Instant};

use rpc::Client;
use serde_json::{Value, json};

async fn node(user: &Client, id: &str) -> Value {
    let tree = user.request("rail.tree", ()).await.unwrap();
    tree.as_array()
        .unwrap()
        .iter()
        .find(|n| n["id"] == id)
        .cloned()
        .unwrap()
}

async fn until(what: &str, mut ready: impl AsyncFnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(30);
    let mut beat = tokio::time::interval(Duration::from_millis(50));
    while !ready().await {
        assert!(Instant::now() < end, "timed out: {what}");
        beat.tick().await;
    }
}

fn lines(path: &Path) -> Vec<Value> {
    std::fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn srr10252b_a_prompt_to_a_stopped_reviewer_by_name_resumes_it() {
    let project = tempfile::tempdir().unwrap();
    let data = tempfile::tempdir().unwrap();
    let logs = tempfile::tempdir().unwrap();
    let (launches, prompts) = (logs.path().join("launches"), logs.path().join("prompts"));
    let daemon = rupd_harness::start(
        Path::new(env!("CARGO_BIN_EXE_rupd")),
        project.path(),
        false,
        |command| {
            command
                .env("ROUNDUP_DATA_DIR", data.path())
                .env(
                    "ROUNDUP_CLAUDE_BIN",
                    Path::new(env!("CARGO_MANIFEST_DIR")).join("../rup/tests/e2e/fake_claude.py"),
                )
                .env("CLAUDE_CONFIG_DIR", data.path().join("config"))
                .env("FAKE_CLAUDE_LAUNCH_LOG", &launches)
                .env("FAKE_CLAUDE_PROMPT_LOG", &prompts)
                .env(
                    "ROUNDUP_RUP_BIN",
                    Path::new(env!("CARGO_BIN_EXE_rupd")).with_file_name("rup"),
                );
        },
    );
    let user = Client::connect(&daemon.socket).await.unwrap();
    let door = user
        .request(
            "rail.createWorkstream",
            json!({"name":"work","parent":null}),
        )
        .await
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let id = user
        .request(
            "agent.spawn",
            json!({"name":"review","parent":door,"cwd":project.path(),"prompt":"review the head"}),
        )
        .await
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    until("the reviewer idles", async || {
        node(&user, &id).await["status"]["kind"] == "idle"
    })
    .await;
    user.request("agent.stop", json!({"id": id})).await.unwrap();
    until("the row can resume", async || {
        node(&user, &id).await["can_resume"] == true
    })
    .await;
    let before = node(&user, &id).await;
    let first = lines(&launches);
    assert_eq!(first.len(), 1);

    let coordinator = Client::connect(&daemon.socket).await.unwrap();
    coordinator
        .request(
            "daemon.identify",
            json!({"actor":{"kind":"agent","id":door,"parent":null}}),
        )
        .await
        .unwrap();
    coordinator
        .request("agent.prompt", json!({"id":"review","text":"head moved"}))
        .await
        .unwrap();

    until("the prompt reached the reviewer", async || {
        lines(&prompts).iter().any(|p| p["prompt"] == "head moved")
    })
    .await;
    let launched = lines(&launches);
    assert_eq!(launched.len(), 2);
    let argv: Vec<&str> = launched[1]["argv"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a.as_str().unwrap())
        .collect();
    let at = argv.iter().position(|a| *a == "--resume").unwrap();
    assert!(!argv[at + 1].is_empty());
    assert_eq!(launched[1]["cwd"], first[0]["cwd"]);
    let sent = lines(&prompts);
    assert_eq!(
        sent.iter().filter(|p| p["prompt"] == "head moved").count(),
        1
    );
    assert!(
        sent.iter()
            .all(|p| p["resume"] == true || p["prompt"] != "head moved")
    );
    let after = node(&user, &id).await;
    for key in ["name", "parent", "work", "worktree", "has_conversation"] {
        assert_eq!(after[key], before[key], "{key}");
    }
}
