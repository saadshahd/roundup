#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#![allow(clippy::disallowed_methods)]
#[path = "support/left.rs"]
mod left;
#[path = "support/rupd_harness.rs"]
mod rupd_harness;

use std::path::PathBuf;
use std::time::{Duration, Instant};

use left::left;

#[test]
fn amg12_a_new_daemon_ends_what_an_earlier_run_of_its_project_left() {
    let dir = tempfile::tempdir().unwrap();
    let data_dir = tempfile::tempdir().unwrap();
    let data = data_dir.path().canonicalize().unwrap();
    let bin = PathBuf::from(env!("CARGO_BIN_EXE_rupd"));
    let start = |socket: &str| {
        rupd_harness::start(&bin, dir.path(), true, |cmd| {
            cmd.env("ROUNDUP_DATA_DIR", &data)
                .env("RUPD_SOCKET", dir.path().join(socket));
        })
    };
    let earlier = start("3-roundup-61655.sock");
    let project = rupd::data::project_data(&data, dir.path()).unwrap();
    let orphan = left(
        dir.path(),
        &[
            ("ROUNDUP_AGENT", "192".as_ref()),
            ("RUPD_SOCKET", earlier.socket.as_os_str()),
            ("ROUNDUP_PROJECT_DATA", project.as_os_str()),
        ],
    );
    let unmarked = left(dir.path(), &[]);
    drop(earlier);
    assert!(
        orphan.runs(),
        "the earlier run's end leaves its Agent's process"
    );

    let log = data.join("rupd.log");
    let (changed, changes) = std::sync::mpsc::channel();
    let mut watcher = notify::recommended_watcher(move |_| {
        let _ = changed.send(());
    })
    .unwrap();
    notify::Watcher::watch(&mut watcher, &data, notify::RecursiveMode::NonRecursive).unwrap();
    let _later = start("1-roundup-80249.sock");
    let line = "memory guard: ended 1 processes left by Agent 192";
    let until = Instant::now() + Duration::from_secs(5);
    let logged = || {
        std::fs::read_to_string(&log)
            .unwrap_or_default()
            .lines()
            .any(|l| l.ends_with(line))
    };
    while !logged() {
        let left = until.saturating_duration_since(Instant::now());
        if changes.recv_timeout(left).is_err() {
            break;
        }
    }
    assert!(
        !orphan.runs(),
        "a new Daemon of the Project ends what its earlier run left within 5 s"
    );
    assert!(unmarked.runs(), "an unmarked process keeps running");
}
