use serde_json::{Value, json};
use std::sync::Arc;
use tokio::net::UnixListener;

#[path = "pd12537_pad_restore/who.rs"]
mod who;
use who::Who;

struct World {
    _dir: tempfile::TempDir,
    client: Who,
    server: tokio::task::JoinHandle<std::io::Result<()>>,
}
impl Drop for World {
    fn drop(&mut self) {
        self.server.abort();
    }
}
async fn world() -> World {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("rupd.sock");
    let (daemon, watchers) = rupd::Daemon::open(dir.path()).unwrap();
    let daemon = Arc::new(daemon);
    let server = tokio::spawn(rupd::serve(
        UnixListener::bind(&socket).unwrap(),
        daemon,
        watchers,
    ));
    let client = Who::connect(&socket).await;
    World {
        _dir: dir,
        client,
        server,
    }
}
async fn call(w: &World, method: &str, p: Value) -> Value {
    w.client.request(method, p).await.unwrap()
}

async fn deleted(w: &World, name: &str) -> Value {
    let pad = call(w, "pad.create", json!({"name":name,"text":"kept\n"})).await;
    call(w,"pad.delete",json!({"name":name,"operation":format!("delete-{name}"),"expectedIncarnation":pad["incarnation"]})).await
}

async fn redo(w: &World, restored: &Value, project: Option<Value>) {
    let pad = &restored["pad"];
    let mut params = json!({
        "restoredOperation":"delete-notes","operation":"again",
        "expectedIncarnation":pad["incarnation"],"expectedRevision":pad["revision"],
        "expectedHome":pad["home"],
    });
    if let Some(project) = project {
        params["project"] = project;
    }
    call(w, "pad.redoDelete", params).await;
    assert_eq!(call(w, "pad.list", Value::Null).await, json!([]));
}

#[tokio::test]
async fn pd12537_an_omitted_project_restores_a_pad_of_this_project() {
    let w = world().await;
    deleted(&w, "notes").await;
    let restored = call(&w, "pad.restore", json!({"operation":"delete-notes"})).await;
    assert_eq!(
        call(&w, "pad.read", json!({"name":"notes"})).await["name"],
        "notes"
    );
    redo(&w, &restored, None).await;
}

#[tokio::test]
async fn pd12537_the_daemon_key_names_this_project_for_pad_restore() {
    let w = world().await;
    deleted(&w, "notes").await;
    let key = call(&w, "daemon.ping", Value::Null).await["projectKey"].clone();
    let restored = call(
        &w,
        "pad.restore",
        json!({"project":key,"operation":"delete-notes"}),
    )
    .await;
    assert_eq!(
        call(&w, "pad.read", json!({"name":"notes"})).await["name"],
        "notes"
    );
    redo(&w, &restored, Some(key)).await;
}

#[tokio::test]
async fn pd12537_a_deletion_of_another_project_is_still_refused() {
    let a = world().await;
    let b = world().await;
    let receipt = deleted(&a, "notes").await;
    deleted(&b, "notes").await;
    let refused = b
        .client
        .request(
            "pad.restore",
            json!({"project":receipt["project"],"operation":"delete-notes"}),
        )
        .await
        .unwrap_err();
    assert_eq!(refused.code, rpc::code::FORBIDDEN);
    assert_eq!(call(&b, "pad.list", Value::Null).await, json!([]));
}
