#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
use serde_json::json;
use std::sync::Arc;
use tokio::net::UnixListener;

fn stored(path: &std::path::Path) -> Vec<(String, Vec<u8>)> {
    let mut entries = Vec::new();
    for entry in std::fs::read_dir(path).unwrap() {
        let entry = entry.unwrap();
        let path = entry.path();
        if path.is_dir() {
            entries.extend(stored(&path));
        } else if path.is_file() && !path.to_string_lossy().ends_with("-shm") {
            entries.push((
                path.to_string_lossy().into_owned(),
                std::fs::read(path).unwrap(),
            ));
        }
    }
    entries.sort();
    entries
}

#[tokio::test]
async fn a32_removed_methods_are_unknown_and_change_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join(".roundup");
    let socket = dir.path().join("rpc.sock");
    let (daemon, watchers) = rupd::Daemon::open(&data).unwrap();
    let daemon = Arc::new(daemon);
    let server = tokio::spawn(rupd::serve(
        UnixListener::bind(&socket).unwrap(),
        daemon,
        watchers,
    ));
    let mut user = rpc::Client::connect(&socket).await.unwrap();
    let door = user
        .request("rail.createWorkstream", json!({"name":"team"}))
        .await
        .unwrap();
    let id = door["id"].as_str().unwrap();
    let todo = user
        .request("todo.create", json!({"title":"retain"}))
        .await
        .unwrap();
    user.request("todo.move", json!({"id":todo["id"],"home":id}))
        .await
        .unwrap();
    user.request("pad.create", json!({"name":"retain","text":"exact text"}))
        .await
        .unwrap();
    user.request("pad.move", json!({"name":"retain","home":id}))
        .await
        .unwrap();
    let sender = rpc::Client::connect(&socket).await.unwrap();
    sender
        .request("daemon.identify", json!({"actor":{"kind":"agent","id":id}}))
        .await
        .unwrap();
    sender
        .request(
            "message.send",
            json!({"to":"you","kind":"note","body":"ordinary history"}),
        )
        .await
        .unwrap();
    std::fs::write(dir.path().join("source.txt"), "original files").unwrap();
    user.request("events.subscribe", ()).await.unwrap();
    let before = stored(dir.path());
    for method in ["workstream.clear", "workstream.handoff"] {
        let error = user.request(method, json!({"id":id,"reason":"retired","without_handoff":true,"summary":"retired","keep_todos":[],"keep_pads":[]})).await.unwrap_err();
        assert_eq!(error.code, rpc::code::METHOD_NOT_FOUND, "{method}: {error}");
        assert_eq!(
            stored(dir.path()),
            before,
            "{method} changed Project storage"
        );
    }
    assert!(
        tokio::time::timeout(std::time::Duration::from_millis(50), user.next_event())
            .await
            .is_err()
    );
    server.abort();
}
