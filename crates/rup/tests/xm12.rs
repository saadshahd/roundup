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
async fn xm12_rup_ext_commands_are_in_help_and_exit_codes_hold() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("ext.sock");
    let staged = json!({"id":"s1","name":"fresh","source":"./x","version":"0.1.0","uses":["decide"],"added":[]});
    let mut seen = stand_in(
        &socket,
        vec![
            ("extension.stage", staged),
            ("extension.install", json!({"dir":"fresh"})),
            ("extension.remove", Value::Null),
            ("extension.list", json!([])),
        ],
    );
    let run = on(&socket);
    let help = out(&run.rup(&["help"]).await);
    assert!(help.contains("rup ext list | add"), "{help}");
    let help = run.rup(&["help", "ext"]).await;
    assert_eq!(code(&help), 0);
    assert!(out(&help).contains("rup ext key <extension> <setting>"));
    let added = run.rup(&["ext", "add", "./x", "--yes"]).await;
    assert_eq!(code(&added), 0, "{}", err(&added));
    assert_eq!(
        request_of(&mut seen, "extension.stage").await,
        json!({"source":"./x"})
    );
    assert_eq!(
        request_of(&mut seen, "extension.install").await,
        json!({"id":"s1"})
    );
    assert_eq!(code(&run.rup(&["ext", "remove", "fresh"]).await), 0);
    assert_eq!(code(&run.rup(&["ext", "list"]).await), 0);
    assert_eq!(code(&run.rup(&["ext", "bogus"]).await), 2);
    let gone = on(&dir.path().join("none.sock"))
        .rup(&["ext", "list"])
        .await;
    assert_eq!(code(&gone), 1);
}
