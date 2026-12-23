#![allow(clippy::disallowed_methods)]
use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};
use tokio::sync::mpsc;

use crate::auto_tests::call;
use crate::connection::Frame;
use crate::tests::daemon_in;
use crate::{Actor, Conn, Daemon};

const NODE: &str = "nodekey:alex-laptop";

struct Room {
    daemon: Arc<Daemon>,
    _dir: tempfile::TempDir,
    shared: String,
    other: String,
}

async fn room() -> Room {
    let dir = tempfile::tempdir().unwrap();
    let daemon = Arc::new(daemon_in(dir.path()));
    daemon.me.get_or_init(|| Arc::downgrade(&daemon));
    let make = |name: &'static str| {
        let daemon = Arc::clone(&daemon);
        async move {
            call(&daemon, "rail.createWorkstream", json!({"name": name})).await["id"]
                .as_str()
                .unwrap()
                .to_owned()
        }
    };
    let shared = make("Shared").await;
    let other = make("Other").await;
    daemon.admit_guest(&shared, "alex", NODE);
    Room {
        daemon,
        _dir: dir,
        shared,
        other,
    }
}

impl Room {
    fn join(&self) -> mpsc::UnboundedReceiver<Frame> {
        let (events, rx) = mpsc::unbounded_channel();
        let mut conn = Conn {
            actor: Actor::user(),
            attested: false,
            settings_granted: false,
            guest: None,
            peer: None,
            peer_key: None,
            events,
            output: None,
        };
        self.daemon
            .bind_guest(&mut conn, &self.shared, "alex", NODE, None)
            .unwrap();
        self.daemon.push_to_guest(&conn);
        rx
    }

    async fn todo_in(&self, title: &str, home: &str) {
        let todo = call(&self.daemon, "todo.create", json!({"title": title})).await;
        let id = todo["id"].as_u64().unwrap();
        call(&self.daemon, "todo.move", json!({"id": id, "home": home})).await;
    }
}

async fn next_push(rx: &mut mpsc::UnboundedReceiver<Frame>) -> Option<Value> {
    loop {
        let frame = tokio::time::timeout(Duration::from_millis(500), rx.recv())
            .await
            .ok()??;
        if let Frame::Value(value) = frame
            && value["method"] == "share.push"
        {
            return Some(value["params"].clone());
        }
    }
}

#[tokio::test]
async fn sh43_a_joined_guest_is_pushed_the_snapshot_at_once() {
    let room = room().await;
    room.todo_in("Ship", &room.shared).await;
    let mut rx = room.join();
    let push = next_push(&mut rx).await.expect("a push");
    assert_eq!(push["snapshot"]["workstream"], room.shared);
    assert_eq!(push["snapshot"]["name"], "Shared");
    assert_eq!(push["todos"][0]["title"], "Ship");
}

#[tokio::test]
async fn sh43_a_changed_row_pushes_each_joined_guest() {
    let room = room().await;
    let mut first = room.join();
    let mut second = room.join();
    next_push(&mut first).await.unwrap();
    next_push(&mut second).await.unwrap();
    room.todo_in("Later", &room.shared).await;
    for rx in [&mut first, &mut second] {
        let mut last = Value::Null;
        while let Some(push) = next_push(rx).await {
            last = push;
        }
        assert_eq!(last["todos"][0]["title"], "Later");
    }
}

#[tokio::test]
async fn sh43_another_workstreams_change_pushes_nothing() {
    let room = room().await;
    let mut rx = room.join();
    next_push(&mut rx).await.unwrap();
    room.todo_in("Elsewhere", &room.other).await;
    assert!(next_push(&mut rx).await.is_none());
}

#[tokio::test]
async fn sh43_a_removed_guest_receives_no_push() {
    let room = room().await;
    let mut rx = room.join();
    next_push(&mut rx).await.unwrap();
    room.daemon.remove_guest(&room.shared, "alex");
    room.todo_in("Secret", &room.shared).await;
    assert!(next_push(&mut rx).await.is_none());
}
