#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::Path;
use std::process::{Child, Command};
use std::time::{Duration, Instant};

fn start_relay(dir: &Path) -> Child {
    let child = Command::new(env!("CARGO_BIN_EXE_rup"))
        .arg("relay")
        .env("ROUNDUP_MACHINE", "1")
        .env("RUPQ_DIR", dir.join("rupq"))
        .env("RUPQ_RELAY_SOCK", dir.join("relay.sock"))
        .env("RUPQ_LIVE_SOCK", dir.join("live.sock"))
        .spawn()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while !dir.join("relay.sock").exists() || !dir.join("live.sock").exists() {
        assert!(Instant::now() < deadline, "the relay did not start");
        std::thread::park_timeout(Duration::from_millis(10));
    }
    child
}

fn exits_within(child: &mut Child, bound: Duration) -> Option<std::process::ExitStatus> {
    let deadline = Instant::now() + bound;
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            return Some(status);
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        }
        std::thread::park_timeout(Duration::from_millis(20));
    }
}

fn gone_ends_relay(remove: impl FnOnce(&Path)) {
    let dir = tempfile::tempdir().unwrap();
    let mut relay = start_relay(dir.path());
    remove(dir.path());
    let status = exits_within(&mut relay, Duration::from_secs(2)).expect("the relay exited");
    assert!(status.success());
}

#[test]
fn tp11049c_relay_exits_once_its_socket_file_is_gone() {
    gone_ends_relay(|dir| std::fs::remove_file(dir.join("relay.sock")).unwrap());
    gone_ends_relay(|dir| std::fs::remove_file(dir.join("live.sock")).unwrap());
}

#[test]
fn tp11049c_relay_exits_once_its_queue_folder_is_gone() {
    gone_ends_relay(|dir| std::fs::remove_dir_all(dir.join("rupq")).unwrap());
}

#[test]
fn tp11049c_relay_keeps_running_while_its_sockets_exist() {
    let dir = tempfile::tempdir().unwrap();
    let mut relay = start_relay(dir.path());
    assert!(exits_within(&mut relay, Duration::from_millis(600)).is_none());
}
