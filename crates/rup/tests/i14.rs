#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::path::Path;
use std::process::Output;
use std::time::Duration;

use serde_json::{Value, json};

#[path = "common/served.rs"]
#[allow(dead_code)]
mod common;

async fn rup(socket: &Path, agent: Option<&str>, args: &[&str]) -> Output {
    let mut command = tokio::process::Command::new(env!("CARGO_BIN_EXE_rup"));
    command
        .args(args)
        .env("RUPD_SOCKET", socket)
        .env_remove("ROUNDUP_AGENT")
        .kill_on_drop(true);
    if let Some(agent) = agent {
        command.env("ROUNDUP_AGENT", agent);
    }
    tokio::time::timeout(Duration::from_secs(30), command.output())
        .await
        .expect("rup ended")
        .unwrap()
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8(bytes.to_vec()).unwrap()
}

#[tokio::test]
async fn i14_agent_spawn_help_names_the_door_only_internal_limit() {
    let none = Path::new("/nonexistent/none");
    let long = text(&rup(none, None, &["help", "agent", "spawn"]).await.stdout);
    assert_eq!(
        long,
        text(&rup(none, None, &["agent", "spawn", "--help"]).await.stdout)
    );
    for word in [
        "Only a Door may start an internal child",
        "`internal`",
        "default",
    ] {
        assert!(long.contains(word), "{word}");
    }
    let example = long
        .lines()
        .find(|line| line.trim_start().starts_with("rup agent spawn /"))
        .unwrap();
    assert!(example.trim_end().ends_with("--scout"), "{example}");
    let order = example.split('\'').nth(1).unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(order).unwrap(),
        json!({"kind": "work", "ask": "<text>", "limits": []})
    );
}

#[tokio::test]
async fn i14_a_non_door_internal_spawn_names_the_door_limit() {
    let rail = common::NamedRail::start().await;
    let cwd = rail.served.dir.path().to_str().unwrap();
    let output = rup(
        &rail.served.socket(),
        Some(&rail.child),
        &[
            "agent",
            "spawn",
            cwd,
            "--role",
            "job",
            "--visibility",
            "internal",
            "--order",
            r#"{"kind":"work","ask":"x","limits":[]}"#,
        ],
    )
    .await;
    assert_eq!(output.status.code(), Some(1));
    let stderr = text(&output.stderr);
    let next = stderr.lines().nth(1).unwrap_or_default();
    assert!(
        next.contains("Door") && next.contains("default"),
        "{stderr}"
    );
}
