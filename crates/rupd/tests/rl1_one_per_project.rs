#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::io::Read;
use std::path::Path;
use std::time::{Duration, Instant};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use contracts::terminal::{SpawnParams, TerminalId};
use serde_json::json;
use wait_timeout::ChildExt as _;

#[path = "support/rupd_harness.rs"]
mod rupd_harness;

const RUPD: &str = env!("CARGO_BIN_EXE_rupd");
const EXIT_BOUND: Duration = Duration::from_secs(5);

fn wait_for_exit(
    daemon: &mut std::process::Child,
    bound: Duration,
) -> Option<std::process::ExitStatus> {
    daemon.wait_timeout(bound).unwrap()
}

#[tokio::test]
async fn rl1a_a_second_daemon_on_one_project_is_refused_until_the_first_dies() {
    let project = tempfile::tempdir().unwrap();
    let mut first = rupd_harness::start(Path::new(RUPD), project.path(), false, |_| {});
    let data = first.data.as_ref().unwrap().path().canonicalize().unwrap();
    let other_socket = project.path().join("second.sock");
    let on_first_data = |socket: &'static str| {
        let data = data.clone();
        let socket = project.path().join(socket);
        move |command: &mut std::process::Command| {
            command
                .env("ROUNDUP_DATA_DIR", data)
                .env("RUPD_SOCKET", socket);
        }
    };

    let mut second = rupd_harness::spawn(
        Path::new(RUPD),
        project.path(),
        false,
        on_first_data("second.sock"),
    );
    let status = wait_for_exit(&mut second.child, EXIT_BOUND).expect("the second Daemon stayed up");
    assert!(!status.success(), "{status}");
    let mut stderr = String::new();
    second
        .stderr
        .take()
        .unwrap()
        .read_to_string(&mut stderr)
        .unwrap();
    assert!(stderr.contains("another rupd already serves"), "{stderr}");
    assert!(
        !other_socket.exists(),
        "the refused Daemon bound its socket"
    );
    let client = rpc::Client::connect(&first.socket).await.unwrap();
    assert_eq!(
        client.request("daemon.ping", ()).await.unwrap()["pong"],
        true
    );

    first.child.kill().unwrap();
    first.child.wait().unwrap();
    let reopened = Instant::now() + EXIT_BOUND;
    let mut third = loop {
        let mut third = rupd_harness::spawn(
            Path::new(RUPD),
            project.path(),
            false,
            on_first_data("third.sock"),
        );
        if wait_for_exit(&mut third.child, Duration::from_millis(500)).is_none() {
            break third;
        }
        assert!(Instant::now() < reopened, "the lock outlived its Daemon");
    };
    third.child.kill().unwrap();
    third.child.wait().unwrap();
}

#[tokio::test]
async fn rl1b_an_attached_daemon_exits_within_its_bound_while_a_blocking_task_hangs() {
    let project = tempfile::tempdir().unwrap();
    let gate = project.path().join("input-gate");
    let mut running = rupd_harness::start(Path::new(RUPD), project.path(), true, |command| {
        command.env("RUPD_TERMINAL_INPUT_GATE", &gate);
    });
    let mut client = rpc::Client::connect(&running.socket).await.unwrap();
    let _output = client.take_output().unwrap();
    let spawned = client
        .request(
            "terminal.spawn",
            SpawnParams {
                cwd: project.path().to_string_lossy().into_owned(),
                command: Some(vec![
                    "/bin/sh".into(),
                    "-c".into(),
                    "exec sleep 1000".into(),
                ]),
                env: std::collections::BTreeMap::new(),
                unset: Vec::new(),
                cols: 80,
                rows: 24,
                machine: None,
            },
        )
        .await
        .unwrap();
    let TerminalId { id } = serde_json::from_value(spawned).unwrap();
    std::fs::write(&gate, "pause").unwrap();
    let write = client.request(
        "terminal.write",
        json!({ "id": id, "data": STANDARD.encode("x") }),
    );
    let _ = tokio::time::timeout(Duration::from_millis(500), write).await;
    let arrived = Instant::now() + Duration::from_secs(5);
    while !gate.with_extension("arrived").exists() {
        assert!(Instant::now() < arrived, "no input write reached the gate");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }

    drop(running.stdin.take());

    assert!(
        wait_for_exit(&mut running.child, EXIT_BOUND).is_some(),
        "the Daemon waited on a hung blocking task"
    );
}
