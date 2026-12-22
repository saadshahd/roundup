#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::os::unix::process::ExitStatusExt as _;
use std::path::{Path, PathBuf};
use std::process::ExitStatus;
use std::time::Duration;

use wait_timeout::ChildExt as _;

#[path = "support/rupd_harness.rs"]
mod rupd_harness;

const HANG_BOUND_MS: &str = "600";
const END_BOUND: Duration = Duration::from_secs(15);
const SIGABRT: i32 = 6;

fn copy_with_its_own_crash_report_name(project: &Path) -> PathBuf {
    let copy = project.join("hw11669-rupd");
    std::fs::copy(env!("CARGO_BIN_EXE_rupd"), &copy).unwrap();
    copy
}

struct Held {
    daemon: rupd_harness::Rupd,
    project: tempfile::TempDir,
    data: PathBuf,
}

async fn hold_the_rail() -> Held {
    let project = tempfile::tempdir().unwrap();
    let gate = project.path().join("rail-gate");
    let daemon = rupd_harness::start(
        &copy_with_its_own_crash_report_name(project.path()),
        project.path(),
        true,
        |command| {
            command
                .env("RUPD_RAIL_GATE", &gate)
                .env("RUPD_HANG_BOUND_MS", HANG_BOUND_MS);
        },
    );
    let data = daemon.data.as_ref().unwrap().path().canonicalize().unwrap();
    std::fs::write(&gate, "hold").unwrap();
    let mut ticks = tokio::time::interval(Duration::from_millis(20));
    tokio::time::timeout(END_BOUND, async {
        while !gate.with_extension("arrived").exists() {
            ticks.tick().await;
        }
    })
    .await
    .expect("the Rail was never held");
    Held {
        daemon,
        project,
        data,
    }
}

fn ended(held: &mut Held) -> ExitStatus {
    held.daemon
        .child
        .wait_timeout(END_BOUND)
        .unwrap()
        .expect("the hung Daemon stayed up")
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn hw11669a_a_held_rail_aborts_the_daemon_and_names_the_lock() {
    let mut held = hold_the_rail().await;
    let client = rpc::Client::connect(&held.daemon.socket).await.unwrap();

    let asked = tokio::spawn(async move { client.request("rail.tree", ()).await });
    let status = ended(&mut held);

    assert!(asked.await.unwrap().is_err(), "the held Rail answered");
    assert_eq!(status.signal(), Some(SIGABRT), "{status}");
    let log = std::fs::read_to_string(held.data.join("rupd.log")).unwrap();
    assert!(log.contains("nobody took the Rail lock"), "{log}");
}

#[tokio::test]
async fn hw11669b_a_held_daemon_ends_and_frees_the_project_when_stdin_closes() {
    let mut held = hold_the_rail().await;

    drop(held.daemon.stdin.take());

    ended(&mut held);
    rupd::data::lock_project(
        &held.data,
        held.project.path(),
        &held.daemon.socket,
        END_BOUND,
    )
    .expect("the ended Daemon still holds the Project");
}
