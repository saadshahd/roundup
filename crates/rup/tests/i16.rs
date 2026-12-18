#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::path::{Path, PathBuf};
use std::process::Output;
use std::time::Duration;

use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::UnixListener;
use tokio::sync::mpsc;

#[path = "common/served.rs"]
#[allow(dead_code)]
mod common;

fn rup_args(socket: &Path) -> tokio::process::Command {
    let mut command = tokio::process::Command::new(env!("CARGO_BIN_EXE_rup"));
    command
        .env("RUPD_SOCKET", socket)
        .env("ROUNDUP_AGENT", "a1")
        .kill_on_drop(true);
    command
}

struct Run(PathBuf);

fn on(socket: &Path) -> Run {
    Run(socket.to_owned())
}

impl Run {
    async fn rup(&self, args: &[&str]) -> Output {
        let mut command = rup_args(&self.0);
        command.args(args);
        tokio::time::timeout(Duration::from_secs(30), command.output())
            .await
            .expect("rup ended")
            .unwrap()
    }
}

fn out(output: &Output) -> String {
    String::from_utf8(output.stdout.clone()).unwrap()
}

fn err(output: &Output) -> String {
    String::from_utf8(output.stderr.clone()).unwrap()
}

fn code(output: &Output) -> i32 {
    output.status.code().unwrap()
}

fn stand_in(socket: &Path, replies: Vec<(&'static str, Value)>) -> mpsc::UnboundedReceiver<Value> {
    let listener = UnixListener::bind(socket).unwrap();
    let (seen, requests) = mpsc::unbounded_channel();
    tokio::spawn(async move {
        loop {
            let (stream, _) = listener.accept().await.unwrap();
            let (seen, replies) = (seen.clone(), replies.clone());
            tokio::spawn(async move {
                let (read, mut write) = stream.into_split();
                let mut lines = BufReader::new(read).lines();
                while let Some(line) = lines.next_line().await.unwrap() {
                    let request: Value = serde_json::from_str(&line).unwrap();
                    let method = request["method"].as_str().unwrap().to_owned();
                    let _ = seen.send(request.clone());
                    let result = replies
                        .iter()
                        .find(|(name, _)| *name == method)
                        .map_or(Value::Null, |(_, reply)| reply.clone());
                    let reply = json!({"jsonrpc":"2.0","id":request["id"],"result":result});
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

async fn request_of(requests: &mut mpsc::UnboundedReceiver<Value>, method: &str) -> Value {
    loop {
        let request = requests.recv().await.expect("the stand-in saw the call");
        if request["method"] == method {
            return request["params"].clone();
        }
    }
}

#[tokio::test]
async fn i16_models_list_prints_the_daemons_models() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("models.sock");
    let engines =
        json!({"engines":[{"id":"claude-code","label":"Claude Code","models":[],"efforts":[]}]});
    let mut seen = stand_in(&socket, vec![("models.list", engines.clone())]);
    let output = on(&socket).rup(&["models", "list"]).await;
    assert_eq!(code(&output), 0, "{}", err(&output));
    assert_eq!(
        serde_json::from_str::<Value>(&out(&output)).unwrap(),
        engines
    );
    request_of(&mut seen, "models.list").await;
    while let Ok(request) = seen.try_recv() {
        assert_ne!(request["method"], "action.list");
    }
}

#[tokio::test]
async fn i16_an_extension_named_models_keeps_its_own_commands() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("ext.sock");
    let row = json!({"name":"models.status","label":"Status","keys":"","args":[],"available":true,"source":"user","summary":"Show status"});
    let mut seen = stand_in(
        &socket,
        vec![
            ("action.list", json!([row])),
            ("action.run", json!({"status":"done"})),
        ],
    );
    let output = on(&socket).rup(&["models", "status"]).await;
    assert_eq!(code(&output), 0, "{}", err(&output));
    request_of(&mut seen, "action.run").await;
}

#[tokio::test]
async fn i16_spawn_help_names_models_list() {
    let dir = tempfile::tempdir().unwrap();
    let help = out(&on(&dir.path().join("none.sock"))
        .rup(&["help", "agent", "spawn"])
        .await);
    assert!(help.contains("rup models list"), "{help}");
}

#[tokio::test]
async fn i17_a_bare_owner_name_is_sent_as_a_string() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("owner.sock");
    let mut seen = stand_in(&socket, Vec::new());
    let run = on(&socket);
    let bare = run
        .rup(&["todo", "assign", "5", "--owner", "Climb 10185 Mac Perf"])
        .await;
    assert_eq!(code(&bare), 0, "{}", err(&bare));
    let bare = request_of(&mut seen, "todo.assign").await;
    let quoted = run
        .rup(&["todo", "assign", "5", "--owner", "\"Climb 10185 Mac Perf\""])
        .await;
    assert_eq!(code(&quoted), 0, "{}", err(&quoted));
    assert_eq!(request_of(&mut seen, "todo.assign").await, bare);
    assert_eq!(bare["owner"], "Climb 10185 Mac Perf");
}

#[tokio::test]
async fn i17_null_and_object_owners_are_still_json() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("json.sock");
    let mut seen = stand_in(&socket, Vec::new());
    let run = on(&socket);
    run.rup(&["todo", "assign", "5", "--owner", "null"]).await;
    assert_eq!(
        request_of(&mut seen, "todo.assign").await["owner"],
        Value::Null
    );
    let object = r#"{"kind":"user","id":"user"}"#;
    run.rup(&["todo", "assign", "5", "--owner", object]).await;
    assert_eq!(
        request_of(&mut seen, "todo.assign").await["owner"],
        json!({"kind":"user","id":"user"})
    );
}

#[tokio::test]
async fn i17_a_broken_object_owner_is_bad_usage() {
    let dir = tempfile::tempdir().unwrap();
    let output = on(&dir.path().join("none.sock"))
        .rup(&["todo", "assign", "5", "--owner", "{nope"])
        .await;
    assert_eq!(code(&output), 2);
    assert!(err(&output).contains("--owner"), "{}", err(&output));
}

const REPORT: [&str; 8] = ["message", "report", "p", "me", "k", "d", "r", "n"];

fn report_with(state: &str) -> Vec<String> {
    let mut args: Vec<String> = REPORT.iter().map(|s| (*s).to_owned()).collect();
    for part in [
        "--target",
        r#"{"id":"t","revision":"1"}"#,
        "--check",
        r#"{"kind":"unsupported","source":"s"}"#,
        "--state",
        state,
    ] {
        args.push(part.to_owned());
    }
    args
}

async fn report(run: &Run, state: &str) -> Output {
    let args = report_with(state);
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    run.rup(&args).await
}

#[tokio::test]
async fn i10767_a_bare_state_name_is_sent_as_a_string() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("state.sock");
    let mut seen = stand_in(&socket, Vec::new());
    let run = on(&socket);
    let bare = report(&run, "reported").await;
    assert_eq!(code(&bare), 0, "{}", err(&bare));
    let bare = request_of(&mut seen, "message.report").await;
    assert_eq!(bare["state"], "reported");
}

#[tokio::test]
async fn i10767_a_quoted_state_is_still_json() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("quoted.sock");
    let mut seen = stand_in(&socket, Vec::new());
    let run = on(&socket);
    let bare = report(&run, "reported").await;
    assert_eq!(code(&bare), 0, "{}", err(&bare));
    let bare = request_of(&mut seen, "message.report").await;
    let quoted = report(&run, "\"reported\"").await;
    assert_eq!(code(&quoted), 0, "{}", err(&quoted));
    assert_eq!(request_of(&mut seen, "message.report").await, bare);
}

#[tokio::test]
async fn i10767_a_broken_object_state_is_bad_usage() {
    let dir = tempfile::tempdir().unwrap();
    let output = report(&on(&dir.path().join("none.sock")), "{nope").await;
    assert_eq!(code(&output), 2);
    assert!(err(&output).contains("--state"), "{}", err(&output));
}

#[tokio::test]
async fn i10767_report_help_shows_a_bare_state_example() {
    let dir = tempfile::tempdir().unwrap();
    let text = out(&on(&dir.path().join("none.sock"))
        .rup(&["help", "message", "report"])
        .await);
    let example = text.rsplit("Example:\n").next().unwrap();
    assert!(example.contains("--state reported"), "{example}");
}

#[tokio::test]
async fn i18_the_cli_prints_truncated_before_beside_next() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("read.sock");
    let read = json!({"from":90,"next":120,"text":"x","truncated":false,"truncated_before":90});
    let _seen = stand_in(&socket, vec![("terminal.read", read)]);
    let output = on(&socket)
        .rup(&["terminal", "read", "3", "--after", "0"])
        .await;
    assert_eq!(code(&output), 0, "{}", err(&output));
    assert!(
        err(&output).contains("truncated_before: 90"),
        "{}",
        err(&output)
    );
}

#[tokio::test]
async fn i18_read_inside_the_buffer_has_no_truncated_before() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("read.sock");
    let read = json!({"from":90,"next":120,"text":"x","truncated":false});
    let _seen = stand_in(&socket, vec![("terminal.read", read)]);
    let output = on(&socket)
        .rup(&["terminal", "read", "3", "--after", "90"])
        .await;
    assert_eq!(code(&output), 0, "{}", err(&output));
    assert!(
        !err(&output).contains("truncated_before"),
        "{}",
        err(&output)
    );
}
