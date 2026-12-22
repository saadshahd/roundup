#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::path::Path;
use std::process::Output;

use serde_json::json;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::UnixListener;

fn rup(socket: &Path, args: &[&str]) -> Output {
    std::process::Command::new(env!("CARGO_BIN_EXE_rup"))
        .args(args)
        .env("RUPD_SOCKET", socket)
        .env("ROUNDUP_AGENT", "a1")
        .output()
        .unwrap()
}

fn stand_in(socket: &Path) {
    let listener = UnixListener::bind(socket).unwrap();
    tokio::spawn(async move {
        loop {
            let (stream, _) = listener.accept().await.unwrap();
            tokio::spawn(async move {
                let (read, mut write) = stream.into_split();
                let mut lines = BufReader::new(read).lines();
                while let Some(line) = lines.next_line().await.unwrap() {
                    let request: serde_json::Value = serde_json::from_str(&line).unwrap();
                    let reply = if request["method"] == "feedback.draft" {
                        json!({"jsonrpc":"2.0","id":request["id"],"error":{"code":-32003,"message":"Automatic reports are off in Settings; draft nothing"}})
                    } else {
                        json!({"jsonrpc":"2.0","id":request["id"],"result":null})
                    };
                    write
                        .write_all(format!("{reply}\n").as_bytes())
                        .await
                        .unwrap();
                }
            });
        }
    });
}

#[tokio::test]
async fn af26_reports_off_prints_the_reason_then_the_settings_hint() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("rupd.sock");
    stand_in(&socket);
    let hint =
        "turn on Automatic reports in Settings, or open an Issue by hand with `gh issue create`";
    let message = "Automatic reports are off in Settings; draft nothing";
    for json_form in [false, true] {
        let socket = socket.clone();
        let output = tokio::task::spawn_blocking(move || {
            let mut args = vec!["feedback", "draft", "probe"];
            if json_form {
                args.push("--json");
            }
            rup(&socket, &args)
        })
        .await
        .unwrap();
        assert_eq!(output.status.code(), Some(1));
        let stderr = String::from_utf8_lossy(&output.stderr);
        if json_form {
            let line: serde_json::Value =
                serde_json::from_str(stderr.lines().next().unwrap()).unwrap();
            assert_eq!(line["error"]["code"], "CONFLICT");
            assert_eq!(line["error"]["message"], message);
            assert_eq!(line["error"]["hint"], hint);
        } else {
            let mut lines = stderr.lines();
            assert_eq!(
                lines.next(),
                Some(format!("rup: {message} (CONFLICT)").as_str())
            );
            assert_eq!(lines.next(), Some(hint));
        }
        assert!(!stderr.contains("rup help feedback draft"));
    }
}
