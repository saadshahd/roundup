#![allow(clippy::disallowed_methods)]
use std::path::{Path, PathBuf};
use std::process::Output;
use std::time::Duration;

use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::UnixListener;
use tokio::sync::mpsc;

pub fn rup_args(socket: &Path) -> tokio::process::Command {
    let mut command = tokio::process::Command::new(env!("CARGO_BIN_EXE_rup"));
    command
        .env("RUPD_SOCKET", socket)
        .env("ROUNDUP_AGENT", "a1")
        .kill_on_drop(true);
    command
}

pub struct Run(PathBuf);

pub fn on(socket: &Path) -> Run {
    Run(socket.to_owned())
}

impl Run {
    pub async fn rup(&self, args: &[&str]) -> Output {
        let mut command = rup_args(&self.0);
        command.args(args);
        tokio::time::timeout(Duration::from_secs(30), command.output())
            .await
            .expect("rup ended")
            .unwrap()
    }
}

pub fn stand_in(
    socket: &Path,
    replies: Vec<(&'static str, Value)>,
) -> mpsc::UnboundedReceiver<Value> {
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
