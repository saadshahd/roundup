#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::collections::BTreeMap;
use std::io::Read as _;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use contracts::terminal::{SpawnParams, TerminalId};
use serde_json::json;
use wait_timeout::ChildExt as _;

#[path = "support/rupd_harness.rs"]
mod rupd_harness;

const EXIT_BOUND: Duration = Duration::from_secs(15);
const RL1_BOUND: Duration = Duration::from_secs(8);
const RL1_WAIT_BOUND: Duration = Duration::from_secs(12);

fn start(attached: bool, stdin: impl FnOnce(&mut Command)) -> Running {
    let dir = tempfile::tempdir().unwrap();
    let daemon = rupd_harness::start(
        Path::new(env!("CARGO_BIN_EXE_rupd")),
        dir.path(),
        attached,
        stdin,
    );
    Running { daemon, _dir: dir }
}

struct Running {
    daemon: rupd_harness::Rupd,
    _dir: tempfile::TempDir,
}

struct Program(u32);

impl Drop for Program {
    fn drop(&mut self) {
        let _ = Command::new("kill")
            .args(["-9", &self.0.to_string()])
            .stderr(Stdio::null())
            .status();
    }
}

fn piped(command: &mut Command) {
    command.stdin(Stdio::piped());
}

fn wait_for_exit(daemon: &mut Child) -> bool {
    let deadline = Instant::now() + EXIT_BOUND;
    while Instant::now() < deadline {
        if daemon.try_wait().unwrap().is_some() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    false
}

fn is_alive(pid: u32) -> bool {
    Command::new("kill")
        .args(["-0", &pid.to_string()])
        .stderr(Stdio::null())
        .status()
        .unwrap()
        .success()
}

async fn spawn_stubborn_program(client: &mut rpc::Client, cwd: &Path) -> Program {
    let mut output = client.take_output().unwrap();
    let params = SpawnParams {
        cwd: cwd.to_string_lossy().into_owned(),
        command: Some(vec![
            "/bin/sh".into(),
            "-c".into(),
            "trap '' HUP; read go; echo pid=$$; exec sleep 1000".into(),
        ]),
        env: BTreeMap::new(),
        unset: Vec::new(),
        cols: 80,
        rows: 24,
        machine: None,
    };
    let reply = client.request("terminal.spawn", params).await.unwrap();
    let TerminalId { id } = serde_json::from_value(reply).unwrap();
    client
        .request("terminal.output", TerminalId { id: id.clone() })
        .await
        .unwrap();
    client
        .request(
            "terminal.write",
            json!({ "id": id, "data": STANDARD.encode("\n") }),
        )
        .await
        .unwrap();
    let mut printed = String::new();
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            if let rpc::OutputFrame::Bytes(out) = output.recv().await.expect("output stays open") {
                printed.push_str(&String::from_utf8_lossy(
                    &STANDARD.decode(out.data).unwrap(),
                ));
                if let Some(pid) = printed
                    .lines()
                    .find_map(|line| line.trim().strip_prefix("pid="))
                    .and_then(|pid| pid.parse().ok())
                {
                    return Program(pid);
                }
            }
        }
    })
    .await
    .expect("the program prints its pid")
}

#[tokio::test]
async fn d1_attached_daemon_exits_when_stdin_closes_and_its_programs_are_gone() {
    let mut running = start(true, piped);
    let mut client = rpc::Client::connect(&running.daemon.socket).await.unwrap();
    let program = spawn_stubborn_program(&mut client, running._dir.path()).await;
    assert!(is_alive(program.0));

    drop(running.daemon.stdin.take());
    drop(running.daemon.stderr.take());

    assert!(
        wait_for_exit(&mut running.daemon.child),
        "the Daemon did not exit"
    );
    assert!(!is_alive(program.0), "the program outlived the Daemon");
}

#[tokio::test]
async fn d1_attached_daemon_exits_cleanly_when_programs_end_by_themselves_during_shutdown() {
    let mut running = start(true, piped);
    let mut client = rpc::Client::connect(&running.daemon.socket).await.unwrap();
    let program = spawn_stubborn_program(&mut client, running._dir.path()).await;
    for _ in 0..30 {
        let params = SpawnParams {
            cwd: running._dir.path().to_string_lossy().into_owned(),
            command: Some(vec!["/bin/sh".into(), "-c".into(), "sleep 0.3".into()]),
            env: BTreeMap::new(),
            unset: Vec::new(),
            cols: 80,
            rows: 24,
            machine: None,
        };
        client.request("terminal.spawn", params).await.unwrap();
    }
    tokio::time::sleep(Duration::from_millis(250)).await;

    drop(running.daemon.stdin.take());

    assert!(
        wait_for_exit(&mut running.daemon.child),
        "the Daemon did not exit"
    );
    let status = running.daemon.child.wait().unwrap();
    assert!(status.success(), "the Daemon exited with {status}");
    assert!(!is_alive(program.0), "the program outlived the Daemon");
}

#[tokio::test]
async fn d1_attached_daemon_exits_when_stdin_is_already_closed() {
    let mut running = start(true, piped);
    drop(running.daemon.stdin.take());

    assert!(
        wait_for_exit(&mut running.daemon.child),
        "the Daemon did not exit"
    );
}

#[tokio::test]
async fn d1_without_attached_a_closed_stdin_changes_nothing() {
    let mut running = start(false, piped);
    drop(running.daemon.stdin.take());
    tokio::time::sleep(Duration::from_millis(500)).await;

    let client = rpc::Client::connect(&running.daemon.socket).await.unwrap();
    let pong = client.request("daemon.ping", ()).await.unwrap();

    assert_eq!(pong["pong"], true);
}

mod startup {
    use std::path::Path;
    use std::process::Stdio;
    use std::time::Duration;

    use tokio::io::AsyncReadExt;
    use tokio::net::unix::pipe::Receiver;
    use tokio::time::timeout;

    use super::rupd_harness;

    const BOUND: Duration = Duration::from_secs(5);

    #[tokio::test]
    async fn z3799b_bound_notification_allows_ping_and_stdin_close_still_stops() {
        let project = tempfile::tempdir().unwrap();
        let mut daemon = rupd_harness::spawn(
            Path::new(env!("CARGO_BIN_EXE_rupd")),
            project.path(),
            true,
            |command| {
                command.arg("--notify-bound").stdout(Stdio::piped());
            },
        );
        let mut stdout =
            Receiver::from_owned_fd(daemon.child.stdout.take().unwrap().into()).unwrap();
        let mut signal = [0; 11];
        timeout(BOUND, stdout.read_exact(&mut signal))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(&signal, b"rupd-bound ");
        let client = timeout(BOUND, rpc::Client::connect(&daemon.socket))
            .await
            .unwrap()
            .unwrap();
        let pong = timeout(BOUND, client.request("daemon.ping", ()))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(pong["pong"], true);

        drop(daemon.stdin.take());
        let mut rest = Vec::new();
        timeout(BOUND, stdout.read_to_end(&mut rest))
            .await
            .unwrap()
            .unwrap();
        assert!(daemon.child.wait().unwrap().success());
        assert_eq!(
            rest.iter().filter(|b| **b == b'\n').count(),
            1,
            "only one notification is published, ending with the start's secret"
        );
    }

    #[tokio::test]
    async fn z3799b_startup_refusal_publishes_no_notification() {
        let project = tempfile::tempdir().unwrap();
        let _listener =
            std::os::unix::net::UnixListener::bind(project.path().join("rupd.sock")).unwrap();
        let mut daemon = rupd_harness::spawn(
            Path::new(env!("CARGO_BIN_EXE_rupd")),
            project.path(),
            true,
            |command| {
                command.arg("--notify-bound").stdout(Stdio::piped());
            },
        );
        let mut stdout =
            Receiver::from_owned_fd(daemon.child.stdout.take().unwrap().into()).unwrap();
        let mut bytes = Vec::new();
        timeout(BOUND, stdout.read_to_end(&mut bytes))
            .await
            .unwrap()
            .unwrap();
        assert!(!daemon.child.wait().unwrap().success());
        assert!(bytes.is_empty(), "bind refusal must not publish success");
        let mut stderr = String::new();
        std::io::Read::read_to_string(&mut daemon.stderr.take().unwrap(), &mut stderr).unwrap();
        assert!(stderr.contains("Address already in use"), "{stderr}");
    }

    #[tokio::test]
    async fn z3799b_closed_notification_reader_stops_even_with_stdin_open() {
        let project = tempfile::tempdir().unwrap();
        let (writer, reader) = tokio::net::unix::pipe::pipe().unwrap();
        drop(reader);
        let mut daemon = rupd_harness::spawn(
            Path::new(env!("CARGO_BIN_EXE_rupd")),
            project.path(),
            true,
            |command| {
                command
                    .arg("--notify-bound")
                    .stdout(writer.into_blocking_fd().unwrap());
            },
        );
        let mut stderr = Receiver::from_owned_fd(daemon.stderr.take().unwrap().into()).unwrap();
        let mut diagnostics = String::new();
        timeout(BOUND, stderr.read_to_string(&mut diagnostics))
            .await
            .unwrap()
            .unwrap();
        assert!(!daemon.child.wait().unwrap().success());
        assert!(diagnostics.contains("rupd: stopping"), "{diagnostics}");
        assert!(diagnostics.contains("Broken pipe"), "{diagnostics}");
    }

    #[tokio::test]
    async fn z3799b_project_open_refusal_publishes_no_notification() {
        let project = tempfile::tempdir().unwrap();
        let mut daemon = rupd_harness::spawn(
            Path::new(env!("CARGO_BIN_EXE_rupd")),
            &project.path().join("missing"),
            true,
            |command| {
                command.arg("--notify-bound").stdout(Stdio::piped());
            },
        );
        let mut stdout =
            Receiver::from_owned_fd(daemon.child.stdout.take().unwrap().into()).unwrap();
        let mut bytes = Vec::new();
        timeout(BOUND, stdout.read_to_end(&mut bytes))
            .await
            .unwrap()
            .unwrap();
        assert!(!daemon.child.wait().unwrap().success());
        assert!(bytes.is_empty(), "Project refusal must not publish success");
        let mut stderr = String::new();
        std::io::Read::read_to_string(&mut daemon.stderr.take().unwrap(), &mut stderr).unwrap();
        assert!(stderr.contains("rupd: refusing to start:"), "{stderr}");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn u4590_owned_shell_and_run_read_the_initial_pty_size_before_drawing() {
    use std::os::unix::fs::PermissionsExt;
    let project = tempfile::tempdir().unwrap();
    let program = project.path().join("size-program");
    std::fs::create_dir(project.path().join("home")).unwrap();
    std::fs::write(&program, r#"#!/usr/bin/env python3
import os, signal, sys
if sys.argv[1:3] == ['plugin', 'test']:
    print('Q11 runtime hook closure: 1 pass'); sys.exit(0)
def draw(marker):
    size = os.get_terminal_size(0)
    print('\033[2J\033[H%s %d %d pid=%d' % (marker, size.columns, size.lines, os.getpid()), flush=True)
signal.pthread_sigmask(signal.SIG_BLOCK, {signal.SIGWINCH})
draw('first')
while True:
    signal.sigwait({signal.SIGWINCH})
    draw('later')
"#).unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
    let daemon = rupd_harness::start(
        Path::new(env!("CARGO_BIN_EXE_rupd")),
        project.path(),
        true,
        |cmd| {
            cmd.env("SHELL", &program)
                .env("ROUNDUP_CLAUDE_BIN", &program)
                .env("ROUNDUP_RUP_BIN", &program)
                .env("HOME", project.path().join("home"))
                .env("CLAUDE_CONFIG_DIR", project.path().join("config"));
        },
    );
    let client = rpc::Client::connect(&daemon.socket).await.unwrap();
    let agent = client
        .request("agent.spawn", json!({"cwd": project.path()}))
        .await
        .unwrap();
    assert!(
        size_frame(&client, &agent["terminal_id"], "first")
            .await
            .contains("first 80 24")
    );
    for method in ["terminal.open", "agent.run"] {
        let params = if method == "terminal.open" {
            json!({"cols": 119, "rows": 41})
        } else {
            json!({"id": agent["id"], "command": [program], "cols": 119, "rows": 41})
        };
        let opened = client.request(method, params).await.unwrap();
        let id = opened["terminal_id"].clone();
        let first = size_frame(&client, &id, "first").await;
        assert!(first.contains("first 119 41"), "{method}: {first}");
        let pid = first.split("pid=").nth(1).unwrap().trim().to_owned();
        client
            .request(
                "terminal.resize",
                json!({"id": id, "cols": 101, "rows": 33}),
            )
            .await
            .unwrap();
        let later = size_frame(&client, &id, "later").await;
        assert!(
            later.contains(&format!("later 101 33 pid={pid}")),
            "{method}: {later}"
        );
    }
}

async fn size_frame(client: &rpc::Client, id: &serde_json::Value, marker: &str) -> String {
    tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            let frame = client
                .request("terminal.screen", json!({"id": id}))
                .await
                .unwrap();
            let lines: Vec<String> = serde_json::from_value(frame["lines"].clone()).unwrap();
            let text = lines.join("\n");
            if text.contains(marker) {
                return text;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("program reports its kernel PTY dimensions")
}

#[tokio::test]
async fn rl11661d_the_lock_names_the_daemon_that_holds_it() {
    let project = tempfile::tempdir().unwrap();
    let first = rupd_harness::start(
        Path::new(env!("CARGO_BIN_EXE_rupd")),
        project.path(),
        false,
        |_| {},
    );

    let data = first.data.as_ref().unwrap().path();
    let holder = rupd::data::lock_holder(data, project.path()).unwrap();

    assert_eq!(holder.pid, first.child.id());
    assert_eq!(holder.socket, first.socket);
    assert!(holder.running());
}

#[tokio::test]
async fn rl1a_a_second_daemon_on_one_project_is_refused_until_the_first_dies() {
    let project = tempfile::tempdir().unwrap();
    let mut first = rupd_harness::start(
        Path::new(env!("CARGO_BIN_EXE_rupd")),
        project.path(),
        false,
        |_| {},
    );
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
        Path::new(env!("CARGO_BIN_EXE_rupd")),
        project.path(),
        false,
        on_first_data("second.sock"),
    );
    let status = second
        .child
        .wait_timeout(RL1_WAIT_BOUND)
        .unwrap()
        .expect("the second Daemon stayed up");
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
    let reopened = Instant::now() + RL1_BOUND;
    let mut third = loop {
        let mut third = rupd_harness::spawn(
            Path::new(env!("CARGO_BIN_EXE_rupd")),
            project.path(),
            false,
            on_first_data("third.sock"),
        );
        if third
            .child
            .wait_timeout(Duration::from_millis(500))
            .unwrap()
            .is_none()
        {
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
    let mut running = rupd_harness::start(
        Path::new(env!("CARGO_BIN_EXE_rupd")),
        project.path(),
        true,
        |command| {
            command.env("RUPD_TERMINAL_INPUT_GATE", &gate);
        },
    );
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
    let mut ticks = tokio::time::interval(Duration::from_millis(20));
    tokio::time::timeout(RL1_BOUND, async {
        while !gate.with_extension("arrived").exists() {
            ticks.tick().await;
        }
    })
    .await
    .expect("no input write reached the gate");

    drop(running.stdin.take());

    assert!(
        running.child.wait_timeout(RL1_BOUND).unwrap().is_some(),
        "the Daemon waited on a hung blocking task"
    );
}

#[tokio::test]
async fn rl1c_a_start_waits_out_a_daemon_that_is_still_stopping() {
    let project = tempfile::tempdir().unwrap();
    let gate = project.path().join("input-gate");
    let mut old = rupd_harness::start(
        Path::new(env!("CARGO_BIN_EXE_rupd")),
        project.path(),
        true,
        |command| {
            command.env("RUPD_TERMINAL_INPUT_GATE", &gate);
        },
    );
    let mut client = rpc::Client::connect(&old.socket).await.unwrap();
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
    let mut ticks = tokio::time::interval(Duration::from_millis(20));
    tokio::time::timeout(RL1_BOUND, async {
        while !gate.with_extension("arrived").exists() {
            ticks.tick().await;
        }
    })
    .await
    .expect("no input write reached the gate");

    let data = old.data.as_ref().unwrap().path().canonicalize().unwrap();
    drop(old.stdin.take());
    let mut next = rupd_harness::start(
        Path::new(env!("CARGO_BIN_EXE_rupd")),
        project.path(),
        false,
        |command| {
            command
                .env("ROUNDUP_DATA_DIR", data)
                .env("RUPD_SOCKET", project.path().join("next.sock"));
        },
    );
    assert!(
        old.child.try_wait().unwrap().is_some(),
        "the new Daemon started while the old one still held the lock"
    );
    let mut stderr = String::new();
    let _ = next.child.kill();
    next.child.wait().unwrap();
    next.stderr
        .take()
        .unwrap()
        .read_to_string(&mut stderr)
        .unwrap();
    assert!(!stderr.contains("refusing to start"), "{stderr}");
}
