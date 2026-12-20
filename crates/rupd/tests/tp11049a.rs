#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::collections::BTreeMap;
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

use contracts::terminal::SpawnParams;
use serde_json::json;

#[path = "support/rupd_harness.rs"]
mod rupd_harness;

const BOUND: Duration = Duration::from_secs(5);

fn table() -> Vec<String> {
    let out = Command::new("ps")
        .args(["eww", "ax", "-o", "pid=,command="])
        .output()
        .unwrap();
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(str::to_owned)
        .collect()
}

fn holding(needle: &str) -> Vec<String> {
    table()
        .into_iter()
        .filter(|line| line.contains(needle))
        .filter(|line| !line.contains("ps eww"))
        .collect()
}

fn wait_until(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + BOUND;
    while !done() {
        assert!(Instant::now() < deadline, "{what}");
        std::thread::park_timeout(Duration::from_millis(50));
    }
}

fn mark(name: &str) -> String {
    format!("NEXTEST_TEST_NAME=tp11049a-{}-{name}", std::process::id())
}

fn start(project: &Path) -> rupd_harness::Rupd {
    rupd_harness::start(
        Path::new(env!("CARGO_BIN_EXE_rupd")),
        project,
        false,
        |_| {},
    )
}

fn open_loop(daemon: &rupd_harness::Rupd, project: &Path, mark: &str) {
    let (name, value) = mark.split_once('=').unwrap();
    let params = SpawnParams {
        cwd: project.to_string_lossy().into_owned(),
        command: Some(vec![
            "python3".into(),
            "-c".into(),
            "import time\nwhile True:\n    time.sleep(1)".into(),
        ]),
        env: BTreeMap::from([(name.to_owned(), value.to_owned())]),
        unset: Vec::new(),
        cols: 80,
        rows: 24,
        machine: None,
    };
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(async {
            let client = rpc::Client::connect(&daemon.socket).await.unwrap();
            client
                .request("terminal.spawn", json!(params))
                .await
                .unwrap();
        });
    wait_until("the Terminal's program started", || {
        !holding(mark).is_empty()
    });
}

#[test]
fn tp11049a_a_passing_test_leaves_no_terminal_program() {
    let project = tempfile::tempdir().unwrap();
    let mark = mark("passing");
    let daemon = start(project.path());
    open_loop(&daemon, project.path(), &mark);
    drop(daemon);
    wait_until("a Terminal program outlived the test", || {
        holding(&mark).is_empty()
    });
}

#[test]
fn tp11049a_a_panicking_test_leaves_no_terminal_program() {
    let project = tempfile::tempdir().unwrap();
    let mark = mark("panicking");
    let caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let daemon = start(project.path());
        open_loop(&daemon, project.path(), &mark);
        panic!("a failing test");
    }));
    assert!(caught.is_err());
    wait_until("a Terminal program outlived the panic", || {
        holding(&mark).is_empty()
    });
}

#[test]
fn tp11049a_a_dead_core_is_not_restarted_by_the_teardown() {
    let project = tempfile::tempdir().unwrap();
    let mark = mark("dead-core");
    let daemon = start(project.path());
    open_loop(&daemon, project.path(), &mark);
    let home = format!("HOME={}", daemon.home().display());
    let cores = || {
        holding(&home)
            .into_iter()
            .filter(|line| line.contains("herdr-core"))
            .collect::<Vec<_>>()
    };
    for line in cores() {
        let pid = line.split_whitespace().next().unwrap().to_owned();
        let _ = Command::new("kill").args(["-9", &pid]).status();
    }
    wait_until("the core did not exit", || cores().is_empty());
    drop(daemon);
    std::thread::park_timeout(Duration::from_millis(500));
    assert!(cores().is_empty(), "{:?}", cores());
}
