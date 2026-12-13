#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

#[path = "support/rupd_harness.rs"]
mod rupd_harness;

use std::path::Path;

#[tokio::test]
async fn b28_through_rupd_the_stderr_line_and_the_callers_error() {
    let dir = tempfile::tempdir().unwrap();
    let mut daemon = rupd_harness::start(
        Path::new(env!("CARGO_BIN_EXE_rupd")),
        dir.path(),
        true,
        |command| {
            command
                .env("RUPD_MESSAGES_FAULT", "route.list")
                .env("ROUNDUP_DATA_DIR", dir.path().join("data"));
        },
    );
    let client = rpc::Client::connect(&daemon.socket).await.unwrap();

    let err = client.request("route.list", ()).await.unwrap_err();
    assert!(err.to_string().contains("injected failure in route.list"));
    assert!(err.to_string().contains(&rpc::code::INTERNAL.to_string()));
    client.request("route.list", ()).await.unwrap();

    daemon.child.kill().unwrap();
    daemon.child.wait().unwrap();
    let log = std::fs::read_to_string(dir.path().join("data/rupd.log")).unwrap();
    let lines: Vec<_> = log.lines().filter(|l| l.contains("failed")).collect();
    assert_eq!(lines.len(), 1, "{log}");
    assert!(
        lines[0].contains(" WARN ")
            && lines[0]
                .ends_with("rupd: messages: route.list failed: injected failure in route.list"),
        "{log}"
    );
}
