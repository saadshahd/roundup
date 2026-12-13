#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
use std::sync::Arc;
use std::time::Duration;

use rpc::Client;
use serde_json::{Value, json};
use tokio::net::UnixListener;

fn params(method: &str, id: &str) -> Value {
    match method {
        "agent.signal" => {
            json!({"id": id, "attempt": "1", "payload": {"hook_event_name": "Notification"}})
        }
        "pad.delete" => json!({"id": id, "name": "none"}),
        "link.read" => json!({"url": "http://127.0.0.1:9/"}),
        "rail.tree" | "pad.list" => json!({}),
        _ => json!({"id": id}),
    }
}

async fn answers_while_the_database_is_write_locked(method: &str) {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("rupd.sock");
    let (daemon, watchers) = rupd::Daemon::open(dir.path()).unwrap();
    let server = tokio::spawn(rupd::serve(
        UnixListener::bind(&socket).unwrap(),
        Arc::new(daemon),
        watchers,
    ));
    let path = dir.path().join("project.db");
    rusqlite::Connection::open(&path)
        .unwrap()
        .execute(
            "INSERT INTO nodes(id,kind,name,parent,ord,attempt,terminal_id) VALUES (1,'agent','A',NULL,0,1,'t')",
            [],
        )
        .unwrap();
    let id = "1".to_owned();
    let agent = Client::connect(&socket).await.unwrap();
    agent
        .request(
            "daemon.identify",
            json!({"actor": {"kind": "agent", "id": id, "parent": null}}),
        )
        .await
        .unwrap();
    let _ = agent.request(method, params(method, &id)).await;

    let (release, hold) = std::sync::mpsc::channel::<()>();
    let (locked, ready) = std::sync::mpsc::channel::<()>();
    let writer = std::thread::spawn(move || {
        let db = rusqlite::Connection::open(path).unwrap();
        db.execute_batch("BEGIN IMMEDIATE").unwrap();
        locked.send(()).unwrap();
        let _ = hold.recv_timeout(Duration::from_secs(5));
        db.execute_batch("COMMIT").unwrap();
    });
    ready.recv().unwrap();
    let queued = Client::connect(&socket).await.unwrap();
    let todo_write =
        tokio::spawn(async move { queued.request("todo.create", json!({"title": "t"})).await });
    tokio::time::sleep(Duration::from_millis(300)).await;

    let answered = tokio::time::timeout(
        Duration::from_millis(100),
        agent.request(method, params(method, &id)),
    )
    .await;
    let _ = release.send(());
    let _ = todo_write.await;
    writer.join().unwrap();
    server.abort();
    assert!(answered.is_ok(), "{method} waited on the held write");
}

macro_rules! cases {
    ($($case:ident: $method:literal),* $(,)?) => {
        mod hm8660b_a_hot_read_answers_while_a_write_is_held {
            $(
                #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
                async fn $case() {
                    super::answers_while_the_database_is_write_locked($method).await;
                }
            )*
        }
    };
}

cases! {
    rail_tree: "rail.tree",
    agent_signal: "agent.signal",
    agent_worktree_state: "agent.worktreeState",
    agent_made: "agent.made",
    pad_list: "pad.list",
    pad_delete: "pad.delete",
    message_reconcile_work: "message.reconcileWork",
    agent_printed_commands: "agent.printedCommands",
    link_read: "link.read",
}
