#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#![allow(clippy::disallowed_methods)]
#[path = "support/rupd_harness.rs"]
mod rupd_harness;

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use rpc::Client;
use serde_json::json;

const BOUND: Duration = Duration::from_secs(30);

const GH: &str = r#"#!/bin/sh
case "$1 $2" in
"api "*)
  printf 'HTTP/2.0 200 OK\r\n\r\n'
  case "$*" in
  */pulls/*) echo '{"number":7,"state":"open","draft":false,"html_url":"https://x/7","head":{"ref":"b","sha":"h1"},"base":{"ref":"main","sha":"m"},"mergeable_state":"dirty"}' ;;
  */check-runs*) echo '{"check_runs":[]}' ;;
  */status) echo '{"statuses":[]}' ;;
  *) echo '[]' ;;
  esac ;;
"pr view") echo '{"number":7,"url":"u","title":"T","body":"","state":"OPEN","isDraft":false,"autoMergeRequest":null,"headRefOid":"h1","mergedAt":null}' ;;
"pr list") echo '[{"number":7,"headRefOid":"h1","mergeStateStatus":"DIRTY","statusCheckRollup":[]}]' ;;
esac
exit 0
"#;

#[tokio::test]
async fn a10171c_a_note_wakes_an_idle_owner() {
    a_note_wakes_an_idle_owner().await;
}

#[tokio::test]
async fn a10240c_a_note_wakes_an_idle_owner() {
    a_note_wakes_an_idle_owner().await;
}

async fn a_note_wakes_an_idle_owner() {
    let dir = tempfile::tempdir().unwrap();
    let data = tempfile::tempdir().unwrap();
    let bin = tempfile::tempdir().unwrap();
    std::fs::write(bin.path().join("gh"), GH).unwrap();
    std::fs::set_permissions(
        bin.path().join("gh"),
        std::fs::Permissions::from_mode(0o755),
    )
    .unwrap();
    let path = format!(
        "{}:{}",
        bin.path().display(),
        std::env::var("PATH").unwrap_or_default()
    );
    let log = dir.path().join("prompts.jsonl");
    let rupd = PathBuf::from(env!("CARGO_BIN_EXE_rupd"));
    let rup = rupd.with_file_name("rup");
    assert!(rup.is_file(), "cargo build -p rup first");
    let fake = Path::new(env!("CARGO_MANIFEST_DIR")).join("../rup/tests/e2e/fake_claude.py");
    let daemon = rupd_harness::start(&rupd, dir.path(), true, |command| {
        command
            .current_dir(dir.path())
            .env("PATH", &path)
            .env("CLAUDE_CONFIG_DIR", dir.path().join("claude-config"))
            .env("ROUNDUP_RUP_BIN", &rup)
            .env("ROUNDUP_CLAUDE_BIN", &fake)
            .env("ROUNDUP_DATA_DIR", data.path())
            .env("FAKE_CLAUDE_PROMPT_LOG", &log);
    });
    let user = Client::connect(&daemon.socket).await.unwrap();
    let door = user
        .request("rail.createWorkstream", json!({"name": "Ship"}))
        .await
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    user.request("rail.startDoor", json!({"id": door, "prompt": "wait"}))
        .await
        .unwrap();
    let owner = Client::connect(&daemon.socket).await.unwrap();
    owner
        .request(
            "daemon.identify",
            json!({"actor": {"kind": "agent", "id": door, "parent": null}}),
        )
        .await
        .unwrap();
    owner
        .request("github.prReady", json!({"number": 7}))
        .await
        .unwrap();
    let mut ticks = tokio::time::interval(Duration::from_millis(100));
    let found = tokio::time::timeout(BOUND, async {
        loop {
            let text = std::fs::read_to_string(&log).unwrap_or_default();
            if text.lines().any(|line| {
                line.contains("inbox") && line.contains("7") && line.contains("conflicts")
            }) {
                return;
            }
            ticks.tick().await;
        }
    })
    .await;
    if found.is_err() {
        let sent = user.request("message.list", json!({"to": door})).await;
        panic!(
            "no note taken: {:?} {sent:?}",
            std::fs::read_to_string(&log)
        );
    }
}
