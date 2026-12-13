#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
use std::sync::Arc;

use rpc::Client;
use serde_json::json;
use tokio::net::UnixListener;

async fn context_of(pin: Option<&str>) -> serde_json::Value {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("rupd.sock");
    let (daemon, watchers) = rupd::Daemon::open(dir.path()).unwrap();
    let server = tokio::spawn(rupd::serve(
        UnixListener::bind(&socket).unwrap(),
        Arc::new(daemon),
        watchers,
    ));
    rusqlite::Connection::open(dir.path().join("project.db"))
        .unwrap()
        .execute(
            "INSERT INTO nodes(id,kind,name,parent,ord,attempt,terminal_id,pin) VALUES (1,'agent','A',NULL,0,1,'t',?)",
            [pin],
        )
        .unwrap();
    let agent = Client::connect(&socket).await.unwrap();
    agent
        .request(
            "daemon.identify",
            json!({"actor": {"kind": "agent", "id": "1", "parent": null}}),
        )
        .await
        .unwrap();
    let context = agent
        .request("agent.context", json!({"id": "1"}))
        .await
        .unwrap();
    server.abort();
    context
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a8645g_agent_context_carries_the_pin_in_order() {
    let context = context_of(Some(r#"{"facts":["a","b"],"draft":"d"}"#)).await;
    assert_eq!(
        context["self"]["pin"],
        json!({"facts": ["a", "b"], "draft": "d"})
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a8645g_a_child_without_a_pin_has_no_pin_field() {
    let context = context_of(None).await;
    assert!(context["self"].as_object().unwrap().get("pin").is_none());
}
