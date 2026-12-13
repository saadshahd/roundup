#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#[path = "common/served.rs"]
mod common;

use contracts::{Actor, ActorKind, IdentifyParams};
use rpc::Client;
use serde_json::{Value, json};

async fn agent(socket: &std::path::Path) -> (Client, Value) {
    let caller = Client::connect(socket).await.unwrap();
    let node = caller
        .request("rail.createWorkstream", json!({"name":"builder"}))
        .await
        .unwrap();
    caller
        .request(
            "daemon.identify",
            serde_json::to_value(&IdentifyParams {
                actor: Actor {
                    kind: ActorKind::Agent,
                    id: node["id"].as_str().unwrap().into(),
                    parent: None,
                },
            })
            .unwrap(),
        )
        .await
        .unwrap();
    (caller, node)
}

fn params(method: &str, path: &std::path::Path) -> Value {
    match method {
        "project.todoUpdate" => json!({"path":path,"id":106,"title":"t","body":null}),
        _ => json!({"path":path,"id":107,"owner":{"kind":"ext","id":"ext:hum","parent":null}}),
    }
}

const METHODS: [&str; 2] = ["project.todoUpdate", "project.todoAssign"];

#[tokio::test]
async fn x9480c_refuse_and_no_app_change_no_todo() {
    let source = tempfile::tempdir().unwrap();
    let socket = source.path().join("source.sock");
    let server = common::serve(source.path(), &socket);
    let (caller, _) = agent(&socket).await;
    let target = tempfile::tempdir().unwrap();
    for method in METHODS {
        let error = caller
            .request(method, params(method, target.path()))
            .await
            .unwrap_err();
        assert_eq!(error.code, -32011, "{method} without an App is APP_CLOSED");
    }
    let mut app = Client::connect(&socket).await.unwrap();
    let mut requests = app.take_requests().unwrap();
    app.request("action.serve", Value::Null).await.unwrap();
    for method in METHODS {
        let call = caller.request(method, params(method, target.path()));
        tokio::pin!(call);
        let request = loop {
            tokio::select! {
                result = &mut call => panic!("{method} completed before the App answered: {result:?}"),
                request = requests.recv() => {
                    let request = request.unwrap();
                    if request["method"] == "action.list" {
                        app.reply(&json!({"jsonrpc":"2.0","id":request["id"],"result":[]})).await.unwrap();
                    } else { break request; }
                }
            }
        };
        assert_eq!(request["method"], method);
        app.reply(&json!({"jsonrpc":"2.0","id":request["id"],"error":{"code":-32002,"message":"The user refused"}})).await.unwrap();
        assert_eq!(call.await.unwrap_err().code, -32002);
    }
    server.abort();
}

#[tokio::test]
async fn x9480c_no_path_starts_an_agent_for_a_todo() {
    let source = tempfile::tempdir().unwrap();
    let socket = source.path().join("source.sock");
    let server = common::serve(source.path(), &socket);
    let (caller, node) = agent(&socket).await;
    let mut app = Client::connect(&socket).await.unwrap();
    let mut requests = app.take_requests().unwrap();
    app.request("action.serve", Value::Null).await.unwrap();
    let target = tempfile::tempdir().unwrap();
    let file = target.path().join("file");
    std::fs::write(&file, "").unwrap();
    for method in METHODS {
        assert_eq!(
            caller
                .request(method, params(method, &file))
                .await
                .unwrap_err()
                .code,
            -32001,
            "{method} at a file is NOT_FOUND"
        );
        let call = caller.request(method, params(method, target.path()));
        tokio::pin!(call);
        let request = loop {
            tokio::select! {
                result = &mut call => panic!("{method} completed before the App answered: {result:?}"),
                request = requests.recv() => {
                    let request = request.unwrap();
                    if request["method"] == "action.list" {
                        app.reply(&json!({"jsonrpc":"2.0","id":request["id"],"result":[]})).await.unwrap();
                    } else { break request; }
                }
            }
        };
        assert_eq!(request["method"], method);
        assert_eq!(request["params"]["agent"]["id"], node["id"]);
        assert_eq!(
            request["params"]["id"],
            if method == METHODS[0] { 106 } else { 107 }
        );
        app.reply(&json!({"jsonrpc":"2.0","id":request["id"],"error":{"code":-32602,"message":"no Todo"}})).await.unwrap();
        call.await.unwrap_err();
    }
    server.abort();
}
