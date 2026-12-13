#![allow(clippy::unwrap_used)]
use serde_json::json;
use std::sync::Arc;
use tokio::net::UnixListener;

#[tokio::test]
async fn rr8703a_the_daemon_refuses_the_removed_agent_methods() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("rpc.sock");
    let (daemon, watchers) = rupd::Daemon::open(&dir.path().join(".roundup")).unwrap();
    let server = tokio::spawn(rupd::serve(
        UnixListener::bind(&socket).unwrap(),
        Arc::new(daemon),
        watchers,
    ));
    let user = rpc::Client::connect(&socket).await.unwrap();
    let params = json!({"id": "nobody"});
    for method in [
        "agent.readback",
        "agent.readbackStart",
        "agent.explain",
        "agent.findDefects",
    ] {
        let error = user.request(method, params.clone()).await.unwrap_err();
        assert_eq!(error.code, rpc::code::METHOD_NOT_FOUND, "{method}: {error}");
    }
    for method in ["agent.callPaths", "agent.repeatScan"] {
        let error = user.request(method, params.clone()).await.unwrap_err();
        assert_ne!(error.code, rpc::code::METHOD_NOT_FOUND, "{method}: {error}");
    }
    server.abort();
}
