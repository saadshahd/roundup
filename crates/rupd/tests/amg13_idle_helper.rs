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

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use left::{Left, left_program};
use rpc::Client;
use serde_json::json;

#[test]
#[ignore = "run by amg13_a_live_agents_idle_helper_is_stopped as the program that holds a port"]
fn amg13_listener() {
    let file = std::env::var_os("AMG13_PORT_FILE").unwrap();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    std::fs::write(&file, listener.local_addr().unwrap().port().to_string()).unwrap();
    loop {
        std::thread::park();
    }
}

fn listening(dir: &Path, name: &str, marks: &[(&str, &OsStr)]) -> Left {
    let port = dir.join(name);
    let mut env = marks.to_vec();
    env.push(("AMG13_PORT_FILE", port.as_os_str()));
    let held = left_program(
        &std::env::current_exe().unwrap(),
        &[
            "--ignored".as_ref(),
            "--exact".as_ref(),
            "amg13_listener".as_ref(),
            "--nocapture".as_ref(),
        ],
        &env,
    );
    let until = Instant::now() + Duration::from_secs(10);
    while !port.is_file()
        || std::fs::read_to_string(&port)
            .unwrap_or_default()
            .is_empty()
    {
        assert!(Instant::now() < until, "the program listens within 10 s");
        std::thread::yield_now();
    }
    held
}

#[tokio::test]
async fn amg13_a_live_agents_idle_helper_is_stopped() {
    let dir = tempfile::tempdir().unwrap();
    let bin = PathBuf::from(env!("CARGO_BIN_EXE_rupd"));
    let rup = bin.with_file_name("rup");
    assert!(rup.is_file(), "cargo build -p rup first");
    let mut daemon = rupd_harness::start(&bin, dir.path(), true, |cmd| {
        cmd.env("ROUNDUP_RUP_BIN", rup)
            .env("RUPD_IDLE_HELPER_WINDOW_MS", "3000")
            .env(
                "ROUNDUP_CLAUDE_BIN",
                Path::new(env!("CARGO_MANIFEST_DIR")).join("../rup/tests/e2e/fake_claude.py"),
            )
            .env("CLAUDE_CONFIG_DIR", dir.path().join("config"))
            .env("FAKE_CLAUDE_LAUNCH_LOG", dir.path().join("launches"))
            .env("FAKE_CLAUDE_INPUT_LOG", dir.path().join("inputs"));
    });
    let stderr = daemon.stderr.take().unwrap();
    std::thread::spawn(move || std::io::copy(&mut { stderr }, &mut std::io::sink()));
    let log = daemon.data.as_ref().unwrap().path().join("rupd.log");
    let user = Client::connect(&daemon.socket).await.unwrap();
    let door = user
        .request("rail.createWorkstream", json!({"name": "work"}))
        .await
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    user.request("rail.startDoor", json!({"id": door}))
        .await
        .unwrap();
    let caller = Client::connect(&daemon.socket).await.unwrap();
    caller
        .request(
            "daemon.identify",
            json!({"actor": {"kind": "agent", "id": door}}),
        )
        .await
        .unwrap();
    let spawn = |name: &'static str| {
        caller.request(
            "agent.spawn",
            json!({"cwd": dir.path(), "name": name, "scout": true, "role": "job",
                "order": {"kind": "work", "title": "Work", "ask": "Work", "done": "Done", "limits": []}}),
        )
    };
    let agent = spawn("worker").await.unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();

    let socket = daemon.socket.as_os_str();
    let helper = listening(
        dir.path(),
        "helper.port",
        &[("ROUNDUP_AGENT", agent.as_ref()), ("RUPD_SOCKET", socket)],
    );
    let users = listening(dir.path(), "users.port", &[]);
    spawn("waker").await.unwrap();

    let (changed, changes) = std::sync::mpsc::channel();
    let mut watcher = notify::recommended_watcher(move |_| {
        let _ = changed.send(());
    })
    .unwrap();
    notify::Watcher::watch(
        &mut watcher,
        log.parent().unwrap(),
        notify::RecursiveMode::NonRecursive,
    )
    .unwrap();
    let line = format!(" of Agent {agent}");
    let until = Instant::now() + Duration::from_secs(20);
    let logged = || {
        std::fs::read_to_string(&log)
            .unwrap_or_default()
            .lines()
            .any(|l| l.contains("memory guard: stopped idle ") && l.ends_with(&line))
    };
    while !logged() {
        let left = until.saturating_duration_since(Instant::now());
        if changes.recv_timeout(left).is_err() {
            break;
        }
    }
    assert!(logged(), "the Daemon logs the stop of the idle helper");
    assert!(!helper.runs(), "the idle helper of a live Agent is gone");
    assert!(users.runs(), "a process with no Agent mark keeps running");
    let tree = user.request("rail.tree", json!({})).await.unwrap();
    assert!(
        tree.to_string().contains(&format!("\"id\":\"{agent}\"")),
        "the Agent stays on the Rail"
    );
    assert!(
        !std::fs::read_to_string(&log)
            .unwrap()
            .contains(&format!("left by Agent {agent}")),
        "the Agent did not end"
    );
}
