#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

#[path = "common/served.rs"]
mod common;

use std::io::Write;
use std::path::Path;
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

use common::Served;
use contracts::{ActorKind, EventData, Kind};
use serde_json::json;

const HOOK_TIMEOUT: Duration = Duration::from_secs(5);

impl Served {
    fn signal(&self, agent_id: &str, attempt: &str, stdin: &str) -> Output {
        rup(&self.socket(), &["signal", agent_id], stdin, Some(attempt))
    }
}

fn rup(socket: &Path, args: &[&str], stdin: &str, attempt: Option<&str>) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_rup"));
    command.env_remove("ROUNDUP_ATTEMPT");
    if let Some(value) = attempt {
        command.env("ROUNDUP_ATTEMPT", value);
    }
    let mut rup = command
        .args(args)
        .env("RUPD_SOCKET", socket)
        .env("RUPQ_DIR", socket.with_file_name("rupq"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let _ = rup.stdin.take().unwrap().write_all(stdin.as_bytes());
    let deadline = Instant::now() + HOOK_TIMEOUT;
    while rup.try_wait().unwrap().is_none() {
        if Instant::now() > deadline {
            let _ = rup.kill();
            panic!("rup {args:?} outlasted Claude Code's hook timeout");
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    rup.wait_with_output().unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn a4_signal_signals_the_agent_as_that_agent() {
    let served = Served::start("#!/bin/sh\nsleep 30\n", &[]).await;
    let mut client = rpc::Client::connect(&served.socket()).await.unwrap();
    client
        .request("events.subscribe", json!(null))
        .await
        .unwrap();
    let cwd = served.dir.path().to_string_lossy().into_owned();
    let agent = client
        .request(
            "agent.spawn",
            json!({"cwd": cwd, "prompt": null, "parent": null}),
        )
        .await
        .unwrap();
    let id = agent["id"].as_str().unwrap();

    let out = served.signal(
        id,
        agent["attempt"].as_str().unwrap(),
        r#"{"hook_event_name":"Stop"}"#,
    );

    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let event = tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            let event = client.next_event().await.expect("events stay open");
            if let EventData::AgentStatus(status) = event.data {
                return (event.actor, status);
            }
        }
    })
    .await
    .expect("agent.status arrives");
    let (actor, status) = event;
    assert_eq!((actor.kind, actor.id.as_str()), (ActorKind::Agent, id));
    assert_eq!((status.id.as_str(), status.status.kind), (id, Kind::Idle));
}

#[tokio::test(flavor = "multi_thread")]
async fn mc20_each_signal_carries_the_next_seq_and_the_counter_is_on_disk() {
    let served = Served::start("#!/bin/sh\nsleep 30\n", &[]).await;
    for _ in 0..2 {
        served.signal("999", "1", r#"{"hook_event_name":"Stop"}"#);
    }
    let counter = served
        .socket()
        .with_file_name("rupq")
        .join("seq")
        .join("999");
    assert_eq!(std::fs::read_to_string(counter).unwrap(), "2");
}

#[tokio::test(flavor = "multi_thread")]
async fn a4_signal_rejects_a_payload_that_is_not_json() {
    let served = Served::start("#!/bin/sh\nsleep 30\n", &[]).await;
    let out = served.signal("1", "1", "not json");
    assert_eq!(out.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&out.stderr).contains("payload"));
}

fn spooled(socket: &Path) -> Vec<serde_json::Value> {
    let queue = rpc::spool::queue(&socket.with_file_name("rupq"), socket);
    rpc::spool::pending(&queue)
        .unwrap()
        .iter()
        .map(|item| serde_json::from_str(&item.line().unwrap()).unwrap())
        .collect()
}

#[test]
fn a8473a_signal_spools_and_exits_0_with_no_daemon() {
    let nowhere = tempfile::tempdir().unwrap();
    let socket = nowhere.path().join("missing.sock");
    let out = rup(
        &socket,
        &["signal", "1"],
        r#"{"hook_event_name":"SessionStart"}"#,
        Some("1"),
    );
    assert_eq!(out.status.code(), Some(0));
    assert!(out.stdout.is_empty() && out.stderr.is_empty());
    let lines = spooled(&socket);
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0]["id"], "1:1");
    assert_eq!(lines[0]["method"], "agent.signal");
}

#[test]
fn a8473a_signal_spools_and_exits_0_with_a_slow_daemon() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("silent.sock");
    let listener = std::os::unix::net::UnixListener::bind(&socket).unwrap();
    let connected = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let seen = std::sync::Arc::clone(&connected);
    agents::lane::thread("test", move || {
        let mut held = vec![];
        for stream in listener.incoming() {
            seen.store(true, std::sync::atomic::Ordering::SeqCst);
            held.push(stream);
        }
    })
    .unwrap();
    for _ in 0..2 {
        let out = rup(
            &socket,
            &["signal", "1"],
            r#"{"hook_event_name":"Stop"}"#,
            Some("1"),
        );
        assert_eq!(out.status.code(), Some(0));
    }
    assert!(
        !connected.load(std::sync::atomic::Ordering::SeqCst),
        "rup connected to the Daemon"
    );
    let ids: Vec<_> = spooled(&socket).iter().map(|l| l["id"].clone()).collect();
    assert_eq!(ids, ["1:1", "1:2"]);
}

#[test]
fn a8473a_a_spool_it_cannot_write_exits_1_with_the_cause() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("rupd.sock");
    std::fs::write(dir.path().join("rupq"), "").unwrap();
    let out = rup(
        &socket,
        &["signal", "1"],
        r#"{"hook_event_name":"Stop"}"#,
        Some("1"),
    );
    assert_eq!(out.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&out.stderr).contains("cannot spool the report"));
}

#[test]
fn a8473p_a_signal_its_spool_refuses_is_handed_to_the_daemon() {
    use std::io::{BufRead, BufReader};
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("rupd.sock");
    let stop = r#"{"hook_event_name":"Stop"}"#;
    assert!(
        rup(&socket, &["signal", "1"], stop, Some("1"))
            .status
            .success()
    );
    let queue = rpc::spool::queue(&dir.path().join("rupq"), &socket);
    std::fs::create_dir(queue.join(".1:2")).unwrap();

    let listener = std::os::unix::net::UnixListener::bind(&socket).unwrap();
    let (told, handed) = std::sync::mpsc::channel();
    agents::lane::thread("test", move || {
        let (stream, _) = listener.accept().unwrap();
        for line in BufReader::new(stream.try_clone().unwrap()).lines() {
            let call: serde_json::Value = serde_json::from_str(&line.unwrap()).unwrap();
            let reply = json!({"jsonrpc":"2.0","id":call["id"],"result":null});
            writeln!(&stream, "{reply}").unwrap();
            told.send(call).unwrap();
        }
    })
    .unwrap();
    let out = rup(&socket, &["signal", "1"], stop, Some("1"));
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    assert_eq!(handed.recv().unwrap()["method"], "daemon.identify");
    let call = handed.recv().unwrap();
    assert_eq!(call["method"], "agent.signal");
    assert_eq!(call["params"]["report"], "1:1+");
    assert_eq!(call["params"]["payload"]["hook_event_name"], "Stop");
}

fn os_threads(pid: u32) -> usize {
    if cfg!(target_os = "linux") {
        return std::fs::read_dir(format!("/proc/{pid}/task")).map_or(0, Iterator::count);
    }

    let out = Command::new("ps")
        .args(["-M", "-p", &pid.to_string()])
        .output()
        .unwrap();

    String::from_utf8_lossy(&out.stdout)
        .lines()
        .count()
        .saturating_sub(1)
}

#[test]
fn h15_rup_signal_never_runs_more_than_one_os_thread() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("silent.sock");
    let listener = std::os::unix::net::UnixListener::bind(&socket).unwrap();
    agents::lane::thread("test", move || {
        let mut held = vec![];
        for stream in listener.incoming() {
            held.push(stream);
        }
    })
    .unwrap();

    let mut child = Command::new(env!("CARGO_BIN_EXE_rup"))
        .args(["signal", "1"])
        .env("RUPD_SOCKET", &socket)
        .env("ROUNDUP_ATTEMPT", "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(br#"{"hook_event_name":"Stop"}"#)
        .unwrap();
    let pid = child.id();

    let deadline = Instant::now() + HOOK_TIMEOUT / 2;
    let mut max_tasks = 0;
    while Instant::now() < deadline {
        max_tasks = max_tasks.max(os_threads(pid));
        if child.try_wait().unwrap().is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }

    let _ = child.kill();
    let _ = child.wait();

    assert!(max_tasks > 0, "pid {pid}: never read its thread count");
    assert_eq!(max_tasks, 1, "pid {pid}: expected exactly one OS thread");
}

#[test]
fn a4_signal_with_the_wrong_number_of_arguments_exits_1_not_2() {
    let nowhere = tempfile::tempdir().unwrap().path().join("missing.sock");
    for args in [&["signal"][..], &["signal", "1", "extra"]] {
        let out = rup(&nowhere, args, "{}", Some("1"));
        assert_eq!(out.status.code(), Some(1), "{args:?}");
        assert!(
            String::from_utf8_lossy(&out.stderr).contains("usage"),
            "{args:?}"
        );
    }
}

#[test]
fn a7_signal_missing_or_malformed_attempt_fails_before_connecting() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("never-connect.sock");
    let listener = std::os::unix::net::UnixListener::bind(&socket).unwrap();
    listener.set_nonblocking(true).unwrap();
    for stamp in [
        None,
        Some(""),
        Some("0"),
        Some("01"),
        Some("+1"),
        Some("9223372036854775808"),
    ] {
        let out = rup(&socket, &["signal", "1"], "{}", stamp);
        assert_eq!(out.status.code(), Some(1));
        assert!(String::from_utf8_lossy(&out.stderr).contains("ROUNDUP_ATTEMPT"));
        assert!(
            matches!(listener.accept(), Err(err) if err.kind() == std::io::ErrorKind::WouldBlock)
        );
    }
}

fn rup_in(socket: &std::path::Path, args: &[&str]) -> std::process::Output {
    std::process::Command::new(env!("CARGO_BIN_EXE_rup"))
        .args(args)
        .env("RUPD_SOCKET", socket)
        .env("RUPQ_DIR", socket.with_file_name("rupq"))
        .env_remove("ROUNDUP_MACHINE")
        .stdin(std::process::Stdio::null())
        .output()
        .unwrap()
}

#[test]
fn ay18_rup_names_the_denied_socket_once_and_exits_1() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let locked = dir.path().join("sandbox");
    std::fs::create_dir(&locked).unwrap();
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o0)).unwrap();
    if std::fs::read_dir(&locked).is_ok() {
        return;
    }
    let socket = locked.join("rupd.sock");
    let output = rup_in(&socket, &["--agent", "a1", "agent", "context"]);
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o700)).unwrap();
    let text = String::from_utf8_lossy(&output.stderr).into_owned();
    assert_eq!(output.status.code(), Some(1), "{text}");
    let first = text.lines().next().unwrap();
    assert_eq!(
        first,
        format!(
            "rup: no Daemon answered at {}: the sandbox denied the socket (Operation not permitted)",
            socket.display()
        )
    );
    assert_eq!(text.matches("no Daemon answered").count(), 1, "{text}");
}

#[test]
fn ay18_signal_exits_within_a_second_with_an_unwritable_spool() {
    use std::io::Write;
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("rupd.sock");
    let queue = rpc::spool::queue(&dir.path().join("rupq"), &socket);
    let held = rpc::spool::locked(&queue).unwrap();
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_rup"))
        .args(["signal", "1"])
        .env("RUPD_SOCKET", &socket)
        .env("RUPQ_DIR", dir.path().join("rupq"))
        .env("ROUNDUP_ATTEMPT", "1")
        .env_remove("ROUNDUP_MACHINE")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(br#"{"hook_event_name":"Stop"}"#)
        .unwrap();
    let output = child.wait_with_output().unwrap();
    drop(held);
    assert!(rpc::spool::pending(&queue).unwrap().is_empty());
    let err = String::from_utf8_lossy(&output.stderr);
    assert!(
        !output.status.success() && err.contains("Spool is locked"),
        "{err}"
    );
}
