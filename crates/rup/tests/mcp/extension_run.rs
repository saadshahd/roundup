use std::path::Path;

use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::net::UnixListener;
use tokio::sync::mpsc;

use super::{spawn_shim, write_line};

fn rows() -> Value {
    json!([
        {"name":"hum.step-ended","label":"Report","keys":"","summary":"Report which way a step went","available":true,"source":"user",
         "args":[{"key":"event","type":"string","required":true},{"key":"agent","type":"string"}]},
        {"name":"ci.go","label":"Go","keys":"","summary":"Start a CI run","available":true,"source":"user","args":[]}
    ])
}

fn daemon(socket: &Path) -> mpsc::UnboundedReceiver<Value> {
    serve(socket, true)
}

fn serve(socket: &Path, app_open: bool) -> mpsc::UnboundedReceiver<Value> {
    let listener = UnixListener::bind(socket).unwrap();
    let (ran, runs) = mpsc::unbounded_channel();
    tokio::spawn(async move {
        loop {
            let (stream, _) = listener.accept().await.unwrap();
            let ran = ran.clone();
            tokio::spawn(async move {
                let (read, mut write) = stream.into_split();
                let mut lines = BufReader::new(read).lines();
                while let Ok(Some(line)) = lines.next_line().await {
                    let request: Value = serde_json::from_str(&line).unwrap();
                    let needs_app = !app_open
                        && request["method"] == "action.list"
                        && request["params"]["extensionsOnly"] != true;
                    if needs_app {
                        write_line(
                            &mut write,
                            &json!({"jsonrpc":"2.0","id":request["id"],"error":{"code":-32000,"message":"APP_CLOSED"}}),
                        )
                        .await;
                        continue;
                    }
                    let result = match request["method"].as_str() {
                        Some("action.list") => rows(),
                        Some("action.run") => {
                            let _ = ran.send(request["params"].clone());
                            json!({"status":"done","say":"reported"})
                        }
                        _ => Value::Null,
                    };
                    write_line(
                        &mut write,
                        &json!({"jsonrpc":"2.0","id":request["id"],"result":result}),
                    )
                    .await;
                }
            });
        }
    });
    runs
}

fn refusal_text(result: &rmcp::model::CallToolResult) -> String {
    assert_eq!(result.is_error, Some(true), "{result:?}");
    result.content[0].as_text().unwrap().text.clone()
}

#[tokio::test]
async fn hu217_the_tool_returns_what_rup_returns() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("fake.sock");
    let mut runs = daemon(&socket);
    let shim = spawn_shim(&socket, "a1").await;
    let result = shim
        .call(
            "extension_run",
            json!({"extension":"hum","command":"step-ended","args":[{"key":"event","value":"done"}]}),
        )
        .await;
    assert_eq!(result.is_error, Some(false), "{result:?}");
    assert_eq!(
        super::text(&result),
        json!({"status":"done","say":"reported"})
    );
    assert_eq!(
        runs.recv().await.unwrap(),
        json!({"name":"hum.step-ended","args":[{"key":"event","value":"done"},{"key":"agent","value":"a1"}]})
    );
}

#[tokio::test]
async fn hu217_the_tool_runs_a_command_of_any_extension() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("fake.sock");
    let mut runs = daemon(&socket);
    let shim = spawn_shim(&socket, "a1").await;
    let result = shim
        .call("extension_run", json!({"extension":"ci","command":"go"}))
        .await;
    assert_eq!(result.is_error, Some(false), "{result:?}");
    assert_eq!(
        runs.recv().await.unwrap(),
        json!({"name":"ci.go","args":[]})
    );
}

#[tokio::test]
async fn hu217_the_tool_refuses_with_the_texts_rup_uses() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("fake.sock");
    let mut runs = daemon(&socket);
    let shim = spawn_shim(&socket, "a1").await;
    for (arguments, said) in [
        (
            json!({"extension":"off","command":"go"}),
            "the Extension \\\"off\\\" is off in this Project or not loaded",
        ),
        (
            json!({"extension":"hum","command":"nope"}),
            "the Extension \\\"hum\\\" has no command \\\"nope\\\"",
        ),
        (
            json!({"extension":"hum","command":"step-ended"}),
            "usage: rup hum step-ended --event <string>",
        ),
    ] {
        let refused = refusal_text(&shim.call("extension_run", arguments.clone()).await);
        assert!(refused.contains(said), "{arguments}: {refused}");
    }
    assert!(runs.try_recv().is_err());
}

#[tokio::test]
async fn hu217_the_tool_runs_no_app_action() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("fake.sock");
    let mut runs = daemon(&socket);
    let shim = spawn_shim(&socket, "a1").await;
    let refused = refusal_text(
        &shim
            .call(
                "extension_run",
                json!({"extension":"agent","command":"new"}),
            )
            .await,
    );
    assert!(
        refused.contains("is off in this Project or not loaded"),
        "{refused}"
    );
    assert!(runs.try_recv().is_err());
}

#[tokio::test]
async fn hu217_the_tool_runs_with_no_app() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("fake.sock");
    let mut runs = serve(&socket, false);
    let shim = spawn_shim(&socket, "a1").await;
    let result = shim
        .call("extension_run", json!({"extension":"ci","command":"go"}))
        .await;
    assert_eq!(result.is_error, Some(false), "{result:?}");
    assert_eq!(
        runs.recv().await.unwrap(),
        json!({"name":"ci.go","args":[]})
    );
}
