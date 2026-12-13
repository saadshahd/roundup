#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#[path = "support/rupd_harness.rs"]
mod rupd_harness;

use std::path::Path;

use rpc::Client;
use serde_json::json;

#[test]
fn a5335b_a_restart_resumes_no_finished_child() {
    let project = tempfile::tempdir().unwrap();
    let data = tempfile::tempdir().unwrap();
    let start = || {
        rupd_harness::start(
            Path::new(env!("CARGO_BIN_EXE_rupd")),
            project.path(),
            false,
            |command| {
                command
                    .env("ROUNDUP_DATA_DIR", data.path())
                    .env(
                        "ROUNDUP_CLAUDE_BIN",
                        Path::new(env!("CARGO_MANIFEST_DIR"))
                            .join("../rup/tests/e2e/fake_claude.py"),
                    )
                    .env("CLAUDE_CONFIG_DIR", data.path().join("config"))
                    .env(
                        "ROUNDUP_RUP_BIN",
                        Path::new(env!("CARGO_BIN_EXE_rupd")).with_file_name("rup"),
                    );
            },
        )
    };
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let daemon = start();
    let (_door, child) = runtime.block_on(async {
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
        let child = user
            .request(
                "agent.spawn",
                json!({"name":"review","parent":door,"cwd":project.path()}),
            )
            .await
            .unwrap()["id"]
            .as_str()
            .unwrap()
            .to_owned();
        (door, child)
    });
    drop(daemon);

    let daemon = start();
    runtime.block_on(async {
        let user = Client::connect(&daemon.socket).await.unwrap();
        let tree = user.request("rail.tree", ()).await.unwrap();
        let node = tree
            .as_array()
            .unwrap()
            .iter()
            .find(|n| n["id"] == child)
            .unwrap();
        assert!(node["terminal_id"].is_null(), "{node}");
    });
}
