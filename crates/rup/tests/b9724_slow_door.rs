#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#[path = "common/served.rs"]
mod common;
use common::Served;
use rmcp::ServiceExt;
use rmcp::model::CallToolRequestParams;
use serde_json::{Value, json};
use std::process::Stdio;

#[tokio::test(flavor = "multi_thread")]
async fn b9724_a_send_to_a_slow_door_is_not_an_error() {
    let served = Served::start("#!/bin/sh\nsleep 60\n", &[]).await;
    let client = rpc::Client::connect(&served.socket()).await.unwrap();
    let cwd = served.dir.path().to_string_lossy().into_owned();
    let spawn = |parent: Value| {
        client.request(
            "agent.spawn",
            json!({"cwd": cwd, "prompt": null, "parent": parent}),
        )
    };
    let door = spawn(Value::Null).await.unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let child = spawn(Value::Null).await.unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let mut shim = tokio::process::Command::new(env!("CARGO_BIN_EXE_rup"))
        .args(["mcp", &child])
        .env("RUPD_SOCKET", served.socket())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let transport = (shim.stdout.take().unwrap(), shim.stdin.take().unwrap());
    let shim = ().serve(transport).await.unwrap();
    let body = "report: ".to_owned() + &"x".repeat(4000);

    let arguments = json!({"to": door, "kind": "note", "body": body});
    let request = CallToolRequestParams::new("message_send")
        .with_arguments(arguments.as_object().unwrap().clone());
    let sent = shim.call_tool(request).await.unwrap();

    assert_eq!(sent.is_error, Some(false), "{sent:?}");
    let ledger = client
        .request("message.list", json!({"to": door}))
        .await
        .unwrap();
    let bodies: Vec<&str> = ledger
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|m| m["body"].as_str())
        .filter(|b| b.starts_with("report: "))
        .collect();
    assert_eq!(bodies, [body.as_str()]);
}
