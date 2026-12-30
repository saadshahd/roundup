#![allow(clippy::disallowed_methods)]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::path::Path;
use std::process::Output;

use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::UnixListener;
use tokio::sync::mpsc;

fn rup(socket: &Path, agent: Option<&str>, args: &[&str]) -> Output {
    let mut command = std::process::Command::new(env!("CARGO_BIN_EXE_rup"));
    command
        .args(args)
        .env("RUPD_SOCKET", socket)
        .env_remove("ROUNDUP_AGENT");
    if let Some(agent) = agent {
        command.env("ROUNDUP_AGENT", agent);
    }
    command.output().unwrap()
}

fn held(socket: &Path) -> Vec<Value> {
    let bytes = std::fs::read(socket.with_file_name("pending-calls.json")).unwrap();
    serde_json::from_slice(&bytes).unwrap()
}

fn stand_in(socket: &Path, answers: bool) -> mpsc::UnboundedReceiver<Value> {
    let listener = UnixListener::bind(socket).unwrap();
    let (seen, requests) = mpsc::unbounded_channel();
    tokio::spawn(async move {
        loop {
            let (stream, _) = listener.accept().await.unwrap();
            let seen = seen.clone();
            tokio::spawn(async move {
                let (read, mut write) = stream.into_split();
                let mut lines = BufReader::new(read).lines();
                while let Some(line) = lines.next_line().await.unwrap() {
                    let request: Value = serde_json::from_str(&line).unwrap();
                    let _ = seen.send(request.clone());
                    let reply = match request["method"].as_str().unwrap() {
                        "feedback.failed" if !answers => {
                            json!({"jsonrpc":"2.0","id":request["id"],"error":{"code":-32603,"message":"no"}})
                        }
                        "rail.tree" => json!({"jsonrpc":"2.0","id":request["id"],"result":[]}),
                        _ => json!({"jsonrpc":"2.0","id":request["id"],"result":null}),
                    };
                    write
                        .write_all(format!("{reply}\n").as_bytes())
                        .await
                        .unwrap();
                }
            });
        }
    });
    requests
}

async fn handed(requests: &mut mpsc::UnboundedReceiver<Value>) -> Option<Value> {
    while let Ok(request) = requests.try_recv() {
        if request["method"] == "feedback.failed" {
            return Some(request["params"].clone());
        }
    }
    None
}

#[test]
fn af13_a_call_with_no_daemon_is_held_on_disk() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("rupd.sock");
    let agent = rup(&socket, Some("a1"), &["pad", "list"]);
    assert_eq!(agent.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&agent.stderr).contains("no Daemon answered"));
    let calls = held(&socket);
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0]["agent"], "a1");
    assert_eq!(
        calls[0]["error"],
        format!("no Daemon: socket file missing at {}", socket.display())
    );
    assert!(calls[0]["time"].as_u64().unwrap() > 0);
    assert!(calls[0]["tool"].as_str().unwrap().starts_with("pad_"));
    let user = rup(&socket, None, &["pad", "list", "--agent", "me"]);
    assert_eq!(user.status.code(), Some(1));
    assert_eq!(held(&socket).len(), 2);
    rup(&socket, None, &["api", "list"]);
    assert_eq!(held(&socket).len(), 2);
}

#[test]
fn af37_a_held_call_records_the_cause_and_the_socket() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("rupd.sock");
    rup(&socket, Some("a1"), &["pad", "list"]);
    drop(std::os::unix::net::UnixListener::bind(&socket).unwrap());
    rup(&socket, Some("a1"), &["pad", "list"]);
    let calls = held(&socket);
    let shown = socket.display();
    assert_eq!(
        calls[0]["error"],
        format!("no Daemon: socket file missing at {shown}")
    );
    assert_eq!(
        calls[1]["error"],
        format!("no Daemon: Daemon not answering at {shown}")
    );
}

#[tokio::test]
async fn af13_held_calls_are_handed_over_when_rupd_answers_and_the_file_goes() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("rupd.sock");
    rup(&socket, Some("a1"), &["pad", "list"]);
    let first = held(&socket);
    let mut requests = stand_in(&socket, true);
    let socket_for_call = socket.clone();
    let output = agents::lane::unlaned()
        .joined(move || rup(&socket_for_call, Some("a1"), &["pad", "list"]))
        .await
        .unwrap();
    assert_eq!(output.status.code(), Some(0));
    let params = handed(&mut requests).await.expect("held calls handed over");
    assert_eq!(params["calls"], Value::Array(first));
    assert!(!socket.with_file_name("pending-calls.json").exists());
}

#[tokio::test]
async fn af13_a_failed_handover_keeps_the_file() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("rupd.sock");
    rup(&socket, Some("a1"), &["pad", "list"]);
    let first = held(&socket);
    let mut requests = stand_in(&socket, false);
    let socket_for_call = socket.clone();
    let output = agents::lane::unlaned()
        .joined(move || rup(&socket_for_call, Some("a1"), &["pad", "list"]))
        .await
        .unwrap();
    assert_eq!(output.status.code(), Some(0));
    assert!(handed(&mut requests).await.is_some());
    assert_eq!(held(&socket), first);
}

#[test]
fn af13_the_hold_keeps_the_newest_200() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("rupd.sock");
    for number in 0..205 {
        let text = format!("n{number}");
        rup(&socket, Some("a1"), &["pad", "create", &text]);
    }
    let calls = held(&socket);
    assert_eq!(calls.len(), 200);
    assert!(calls[0]["input"].as_str().unwrap().contains("n5\""));
    assert!(calls[199]["input"].as_str().unwrap().contains("n204\""));
}

fn denied_socket(dir: &Path) -> std::path::PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let shut = dir.join("shut");
    std::fs::create_dir(&shut).unwrap();
    let socket = shut.join("rupd.sock");
    std::fs::set_permissions(&shut, std::fs::Permissions::from_mode(0o0)).unwrap();
    socket
}

fn reopen(socket: &Path) {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(
        socket.parent().unwrap(),
        std::fs::Permissions::from_mode(0o755),
    )
    .unwrap();
}

#[test]
fn af31_a_denied_socket_holds_no_call_on_the_cli() {
    let dir = tempfile::tempdir().unwrap();
    let socket = denied_socket(dir.path());
    let agent = rup(&socket, Some("a1"), &["pad", "list"]);
    reopen(&socket);
    assert_eq!(agent.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&agent.stderr);
    assert!(stderr.contains("the sandbox denied the socket"), "{stderr}");
    assert!(stderr.contains(socket.to_str().unwrap()), "{stderr}");
    assert!(!socket.with_file_name("pending-calls.json").exists());
}
