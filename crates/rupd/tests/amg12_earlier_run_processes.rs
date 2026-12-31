#![allow(clippy::disallowed_methods)]

use crate::{left, rupd_harness};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use left::{Left, left, left_program, named};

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

    let _later = start("1-roundup-80249.sock");
    wait_logged(&data, "memory guard: ended 1 processes left by Agent 192");
    assert!(
        !orphan.runs(),
        "a new Daemon of the Project ends what its earlier run left within 5 s"
    );
    assert!(unmarked.runs(), "an unmarked process keeps running");
}

#[test]
fn amg12_a_new_daemon_ends_a_removed_agents_claude_under_a_running_core() {
    let dir = tempfile::tempdir().unwrap();
    let data_dir = tempfile::tempdir().unwrap();
    let data = data_dir.path().canonicalize().unwrap();
    let bin = PathBuf::from(env!("CARGO_BIN_EXE_rupd"));
    let project = rupd::data::project_data(&data, dir.path()).unwrap();
    let claude = named(dir.path(), "/bin/sleep", "claude");
    let pids = dir.path().join("pids");
    let script = "export ROUNDUP_AGENT=1092 RUPD_SOCKET=\"$1\"; \
                  ROUNDUP_PROJECT_DATA=\"$2\" \"$3\" 600 & a=$!; \
                  \"$3\" 600 & echo $a $! done >\"$4\"; wait";
    let core = left_program(
        &named(dir.path(), "/bin/bash", "herdr-core"),
        &[
            "-c".as_ref(),
            script.as_ref(),
            "core".as_ref(),
            dir.path().join("2-roundup-61655.sock").as_os_str(),
            project.as_os_str(),
            claude.as_os_str(),
            pids.as_os_str(),
        ],
        &[],
    );
    let until = Instant::now() + Duration::from_secs(30);
    let started = |ready: &dyn Fn() -> bool| {
        while !ready() {
            assert!(Instant::now() < until, "the core starts its programs");
            std::thread::sleep(Duration::from_millis(10));
        }
    };
    let written = || std::fs::read_to_string(&pids).unwrap_or_default();
    started(&|| written().ends_with("done\n"));
    let children: Vec<Left> = written()
        .split_whitespace()
        .filter_map(|pid| pid.parse().ok().map(Left))
        .collect();
    let [orphan, unmarked] = &children[..] else {
        panic!("the core starts two programs");
    };
    started(&|| orphan.is("claude") && unmarked.is("claude"));

    let _later = rupd_harness::start(&bin, dir.path(), true, |cmd| {
        cmd.env("ROUNDUP_DATA_DIR", &data)
            .env("RUPD_SOCKET", dir.path().join("1-roundup-80249.sock"));
    });
    wait_logged(&data, "memory guard: ended 1 processes left by Agent 1092");
    assert!(
        !orphan.runs(),
        "a removed Agent's claude ends within 5 s of the Daemon's start"
    );
    assert!(
        unmarked.runs(),
        "a claude that names no data folder keeps running"
    );
    assert!(core.runs(), "the core keeps running");
}

fn wait_logged(data: &Path, line: &str) {
    let log = data.join("rupd.log");
    let (changed, changes) = std::sync::mpsc::channel();
    let mut watcher = notify::recommended_watcher(move |_| {
        let _ = changed.send(());
    })
    .unwrap();
    notify::Watcher::watch(&mut watcher, data, notify::RecursiveMode::NonRecursive).unwrap();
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
}
