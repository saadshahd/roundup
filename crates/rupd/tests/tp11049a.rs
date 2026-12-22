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
        .args(["axeww", "-o", "pid=,command="])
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
        .filter(|line| !line.contains("ps axeww"))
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

fn start_persisting(project: &Path, tmp: &Path, data: &Path) -> rupd_harness::Rupd {
    rupd_harness::start(
        Path::new(env!("CARGO_BIN_EXE_rupd")),
        project,
        false,
        |command| {
            command.env("TMPDIR", tmp).env("ROUNDUP_DATA_DIR", data);
        },
    )
}

fn persisting_tmp() -> tempfile::TempDir {
    let tmp = tempfile::Builder::new()
        .prefix("rc")
        .tempdir_in("/tmp")
        .unwrap();
    std::fs::write(tmp.path().join("herdr-core-persist"), "").unwrap();
    tmp
}

#[test]
fn tp11049a_a_restarted_daemon_ends_what_the_first_one_left() {
    let (project, data) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let tmp = persisting_tmp();
    let mark = mark("restarted");
    let mut first = start_persisting(project.path(), tmp.path(), data.path());
    open_loop(&first, project.path(), &mark);
    first.leave_survivors();
    drop(first);
    let second = start_persisting(project.path(), tmp.path(), data.path());
    assert!(!holding(&mark).is_empty(), "the program outlives a restart");
    drop(second);
    wait_until("a program of the first Daemon outlived the test", || {
        holding(&mark).is_empty()
    });
}

#[test]
fn tp11049a_a_crashed_daemon_never_restarted_leaves_no_terminal_program() {
    let (project, data) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let tmp = persisting_tmp();
    let mark = mark("crashed");
    std::thread::scope(|scope| {
        scope
            .spawn(|| {
                let mut daemon = start_persisting(project.path(), tmp.path(), data.path());
                open_loop(&daemon, project.path(), &mark);
                daemon.leave_survivors();
                drop(daemon);
                assert!(!holding(&mark).is_empty(), "the program outlives a crash");
            })
            .join()
            .unwrap();
    });
    wait_until("a crashed Daemon's program outlived the test", || {
        holding(&mark).is_empty()
    });
}

#[test]
fn tp11049a_the_cleanup_refuses_a_home_that_is_no_scratch_folder() {
    let outside = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
    let scratch = tempfile::tempdir_in("/tmp").unwrap();
    let link = scratch.path().join("link");
    std::os::unix::fs::symlink(outside.path(), &link).unwrap();
    let real = std::env::home_dir().unwrap();
    for home in [outside.path(), &link, Path::new("/tmp"), &real] {
        assert!(
            rupd_harness::isolate::ScratchHome::new(home).is_err(),
            "{} was taken as scratch",
            home.display()
        );
    }
    let real = [scratch.path().to_owned()];
    assert!(rupd_harness::isolate::ScratchHome::outside(&real, scratch.path()).is_err());
    assert!(rupd_harness::isolate::ScratchHome::outside(&[], scratch.path()).is_ok());
}

#[test]
fn tp11049a_the_cleanup_spares_the_test_its_ancestors_and_other_homes() {
    let table = "\
        10 1 shell HOME=/tmp/rhA\n\
        20 10 nextest HOME=/tmp/rhA\n\
        30 20 test HOME=/tmp/rhA\n\
        40 1 herdr-core hold HOME=/tmp/rhA PATH=/bin\n\
        50 1 herdr-core hold HOME=/tmp/rhAB\n\
        60 1 herdr-core hold OLDHOME=/tmp/rhA\n";
    let held = rupd_harness::isolate::held_by(table, &["60".into()], Path::new("/tmp/rhA"), 30);
    assert_eq!(held, ["40", "60"]);
}

#[test]
#[cfg(target_os = "macos")]
fn tp11049a_the_cleanup_ends_a_core_server_that_shows_no_home() {
    if std::env::vars_os().any(|(name, _)| name == "TP11049A_STAND_IN") {
        std::io::stdin().read_line(&mut String::new()).unwrap();
        return;
    }
    let folder = tempfile::tempdir_in("/tmp").unwrap();
    let program = folder.path().join("herdr-core");
    std::fs::copy(std::env::current_exe().unwrap(), &program).unwrap();
    let homes = ["rhA", "rhAB"].map(|name| folder.path().join(name));
    let mut servers = homes.clone().map(|home| {
        let state = home.join(".local/state/herdr-core/t1");
        std::fs::create_dir_all(&state).unwrap();
        let log = std::fs::File::create(state.join("core.log")).unwrap();
        Command::new(&program)
            .args([
                "--exact",
                "tp11049a_the_cleanup_ends_a_core_server_that_shows_no_home",
            ])
            .env_clear()
            .env("TP11049A_STAND_IN", "1")
            .stdout(std::process::Stdio::null())
            .stdin(std::process::Stdio::piped())
            .stderr(log)
            .spawn()
            .unwrap()
    });
    let home = rupd_harness::isolate::ScratchHome::new(&homes[0]).unwrap();
    std::fs::remove_dir_all(&homes[0]).unwrap();
    let ended = std::thread::scope(|scope| {
        let cleanup =
            scope.spawn(|| rupd_harness::isolate::end_cores(&home, None, "/usr/bin:/bin".as_ref()));
        wait_until("the server outlived the cleanup", || {
            servers[0].try_wait().unwrap().is_some()
        });
        cleanup.join().unwrap()
    });
    let spared = servers[1].try_wait().unwrap().is_none();
    servers[1].kill().unwrap();
    servers[1].wait().unwrap();
    ended.unwrap();
    assert!(spared, "the cleanup ended another HOME's server");
}

#[test]
fn tp11049a_the_real_home_is_known_when_a_caller_changed_home() {
    let homes = rupd_harness::isolate::real_homes(Some("/elsewhere".into())).unwrap();
    let account = homes.last().unwrap();
    assert!(
        account.is_dir() && account != Path::new("/elsewhere"),
        "{homes:?}"
    );
    assert!(rupd_harness::isolate::ScratchHome::outside(&homes, account).is_err());
}
