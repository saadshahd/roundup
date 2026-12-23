use std::sync::Arc;
use std::time::Duration;

use rpc::Client;
use serde_json::json;
use tokio::net::UnixListener;

#[expect(clippy::disallowed_methods, reason = "LN11662 exception")]
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a8473j_context_is_answered_while_the_database_is_write_locked() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("rupd.sock");
    let (daemon, watchers) = rupd::Daemon::open(dir.path()).unwrap();
    let daemon = Arc::new(daemon);
    let server = tokio::spawn(rupd::serve(
        UnixListener::bind(&socket).unwrap(),
        Arc::clone(&daemon),
        watchers,
    ));
    rusqlite::Connection::open(dir.path().join("project.db"))
        .unwrap()
        .execute(
            "INSERT INTO nodes(id,kind,name,parent,ord,attempt,terminal_id) VALUES (1,'agent','A',NULL,0,1,'t')",
            [],
        )
        .unwrap();
    daemon.resync_view();
    let id = "1".to_owned();
    let agent = Client::connect(&socket).await.unwrap();
    agent
        .request(
            "daemon.identify",
            json!({"actor": {"kind": "agent", "id": id, "parent": null}}),
        )
        .await
        .unwrap();

    let path = dir.path().join("project.db");
    let (locked, release) = std::sync::mpsc::channel::<()>();
    let (held, ready) = std::sync::mpsc::channel::<()>();
    let writer = std::thread::spawn(move || {
        let db = rusqlite::Connection::open(path).unwrap();
        db.execute_batch("BEGIN IMMEDIATE").unwrap();
        held.send(()).unwrap();
        let _ = release.recv_timeout(Duration::from_secs(2));
        db.execute_batch("COMMIT").unwrap();
    });
    ready.recv().unwrap();

    let writer_b = Client::connect(&socket).await.unwrap();
    let todo_write =
        tokio::spawn(async move { writer_b.request("todo.create", json!({"title": "t"})).await });
    tokio::time::sleep(Duration::from_millis(300)).await;

    for method in ["agent.context", "agent.brief"] {
        tokio::time::timeout(
            Duration::from_secs(1),
            agent.request(method, json!({"id": id})),
        )
        .await
        .unwrap_or_else(|_| panic!("{method} waited on the write lock"))
        .unwrap();
    }
    let _ = locked.send(());
    let _ = todo_write.await;
    writer.join().unwrap();
    server.abort();
}
