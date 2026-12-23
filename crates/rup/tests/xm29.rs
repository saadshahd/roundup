#![allow(clippy::disallowed_methods)]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::path::{Path, PathBuf};
use std::process::Output;
use std::time::Duration;

use rupd::test_support::request_of;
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
    async fn rup_answering(&self, args: &[&str], answer: &str) -> Output {
        let mut command = rup_args(&self.0);
        command
            .args(args)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped());
        let mut child = command.spawn().unwrap();
        let mut stdin = child.stdin.take().unwrap();
        stdin.write_all(answer.as_bytes()).await.unwrap();
        drop(stdin);
        tokio::time::timeout(Duration::from_secs(30), child.wait_with_output())
            .await
            .expect("rup ended")
            .unwrap()
    }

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
                    let reply = if result.get("__error").is_some() {
                        json!({"jsonrpc":"2.0","id":request["id"],"error":{"code":-32001,"message":result["__error"]}})
                    } else {
                        json!({"jsonrpc":"2.0","id":request["id"],"result":result})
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

fn capabilities() -> Value {
    json!([{"dir":"needs-me","name":"needs-me","asked":["decide"],"granted":[],"waiting":[],"switch":true}])
}

#[tokio::test]
async fn xm29_on_asks_then_turns_the_extension_on() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("ext.sock");
    let mut seen = stand_in(
        &socket,
        vec![
            ("extension.capabilities", capabilities()),
            ("extension.setOn", json!({"waiting":[]})),
        ],
    );
    let run = on(&socket);
    let turned = run.rup_answering(&["ext", "on", "needs-me"], "y\n").await;
    assert_eq!(code(&turned), 0, "{}", err(&turned));
    assert!(
        out(&turned).contains("needs-me\nasks: decide"),
        "{}",
        out(&turned)
    );
    assert!(out(&turned).trim_end().ends_with("on"));
    assert_eq!(
        request_of(&mut seen, "extension.setOn").await,
        json!({"dir":"needs-me","on":true})
    );
}

#[tokio::test]
async fn xm29_yes_skips_the_question() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("ext.sock");
    let mut seen = stand_in(
        &socket,
        vec![
            ("extension.capabilities", capabilities()),
            ("extension.setOn", json!({"waiting":[]})),
        ],
    );
    let turned = on(&socket).rup(&["ext", "on", "needs-me", "--yes"]).await;
    assert_eq!(code(&turned), 0, "{}", err(&turned));
    assert_eq!(
        request_of(&mut seen, "extension.setOn").await,
        json!({"dir":"needs-me","on":true})
    );
}

#[tokio::test]
async fn xm29_declining_changes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("ext.sock");
    let mut seen = stand_in(
        &socket,
        vec![
            ("extension.capabilities", capabilities()),
            ("extension.setOn", json!({"waiting":[]})),
        ],
    );
    let run = on(&socket);
    let declined = run.rup_answering(&["ext", "on", "needs-me"], "n\n").await;
    assert_eq!(code(&declined), 1);
    assert!(
        err(&declined).contains("rup: not turned on"),
        "{}",
        err(&declined)
    );
    assert_eq!(code(&run.rup(&["ext", "list"]).await), 0);
    request_of(&mut seen, "extension.capabilities").await;
    request_of(&mut seen, "extension.list").await;
}

#[tokio::test]
async fn xm29_off_turns_the_extension_off_without_asking() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("ext.sock");
    let mut seen = stand_in(&socket, vec![("extension.setOn", json!({"waiting":[]}))]);
    let turned = on(&socket).rup(&["ext", "off", "needs-me"]).await;
    assert_eq!(code(&turned), 0, "{}", err(&turned));
    assert_eq!(out(&turned).trim(), "off");
    assert_eq!(
        request_of(&mut seen, "extension.setOn").await,
        json!({"dir":"needs-me","on":false})
    );
}

#[tokio::test]
async fn xm29_an_unknown_extension_exits_1_naming_not_found() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("ext.sock");
    let _seen = stand_in(
        &socket,
        vec![
            ("extension.capabilities", json!([])),
            ("extension.setOn", json!({"__error":"Extension nope"})),
        ],
    );
    let turned = on(&socket).rup(&["ext", "on", "nope", "--yes"]).await;
    assert_eq!(code(&turned), 1);
    assert!(err(&turned).contains("(NOT_FOUND)"), "{}", err(&turned));
}

#[tokio::test]
async fn xm29_help_names_on_and_off() {
    let dir = tempfile::tempdir().unwrap();
    let help = on(&dir.path().join("none.sock"))
        .rup(&["ext", "--help"])
        .await;
    let text = out(&help);
    assert!(text.contains("rup ext on <extension>"), "{text}");
    assert!(text.contains("rup ext off <extension>"), "{text}");
    assert!(text.contains("in Settings or with rup ext on"), "{text}");
}
