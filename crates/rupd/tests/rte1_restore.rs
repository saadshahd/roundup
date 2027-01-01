use serde_json::{Value, json};
use std::sync::Arc;
use tokio::net::UnixListener;

struct Fixture {
    _dir: tempfile::TempDir,
    user: rpc::Client,
}

async fn open(seed: impl FnOnce(&rusqlite::Connection)) -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join(".roundup");
    drop(rupd::Daemon::open(&data).unwrap());
    seed(&rusqlite::Connection::open(data.join("project.db")).unwrap());
    let (daemon, watchers) = rupd::Daemon::open(&data).unwrap();
    let socket = dir.path().join("rpc.sock");
    tokio::spawn(rupd::serve(
        UnixListener::bind(&socket).unwrap(),
        Arc::new(daemon),
        watchers,
    ));
    let user = rpc::Client::connect(&socket).await.unwrap();
    Fixture { _dir: dir, user }
}

impl Fixture {
    async fn tree(&self) -> Value {
        let mut tree = self.user.request("rail.tree", Value::Null).await.unwrap();
        for node in tree.as_array_mut().unwrap() {
            if let Some(status) = node["status"].as_object_mut() {
                status.remove("since");
            }
        }
        tree
    }

    async fn stored(&self) -> (Value, Value) {
        let mut todos = self.user.request("todo.list", Value::Null).await.unwrap();
        for todo in todos.as_array_mut().unwrap() {
            todo.as_object_mut().unwrap().remove("updated_at");
        }
        let mut pads = self.user.request("pad.list", Value::Null).await.unwrap();
        for pad in pads.as_array_mut().unwrap() {
            pad.as_object_mut().unwrap().remove("updated_at");
        }
        (todos, pads)
    }
}

#[tokio::test]
async fn rte1a_restore_brings_the_whole_workstream_back_in_place() {
    let f = open(|db| {
        db.execute_batch(
            "INSERT INTO nodes(id,kind,name,ord) VALUES(1,'workstream','team',0);
             INSERT INTO nodes(id,kind,name,parent,ord) VALUES(2,'group','inner',1,0),(3,'agent','beside',1,1);
             INSERT INTO nodes(id,kind,name,parent,ord) VALUES(4,'agent','deep',2,0);",
        )
        .unwrap();
    })
    .await;
    let ws = json!("1");
    let todo = f
        .user
        .request("todo.create", json!({"title":"open"}))
        .await
        .unwrap();
    f.user
        .request("todo.move", json!({"id":todo["id"],"home":ws}))
        .await
        .unwrap();
    f.user
        .request("pad.create", json!({"name":"notes","text":"exact text"}))
        .await
        .unwrap();
    f.user
        .request("pad.move", json!({"name":"notes","home":ws}))
        .await
        .unwrap();
    let tree = f.tree().await;
    let stored = f.stored().await;

    let removed = f
        .user
        .request("rail.remove", json!({"id":ws,"operation":"remove"}))
        .await
        .unwrap();

    assert_eq!(removed["kept"], json!([]));
    assert_eq!(f.tree().await, json!([]));
    assert_eq!(f.stored().await, (json!([]), json!([])));
    f.user
        .request("rail.restore", removed["deletion"].clone())
        .await
        .unwrap();
    assert_eq!(f.tree().await, tree);
    assert_eq!(f.stored().await, stored);
}

#[tokio::test]
async fn rte1b_restore_returns_group_and_children_in_place() {
    let f = open(|db| {
        db.execute_batch(
            "INSERT INTO nodes(id,kind,name,ord) VALUES(1,'group','outer',0),(2,'agent','sibling',1);
             INSERT INTO nodes(id,kind,name,parent,ord) VALUES(3,'agent','child',1,0),(4,'group','nested',1,1);
             INSERT INTO nodes(id,kind,name,parent,ord) VALUES(5,'agent','grandchild',4,0);",
        )
        .unwrap();
    })
    .await;
    let group = 1;
    let tree = f.tree().await;

    let removed = f
        .user
        .request(
            "rail.remove",
            json!({"id":group.to_string(),"operation":"group"}),
        )
        .await
        .unwrap();

    assert_eq!(removed["kept"], json!([]));
    let left = f.tree().await;
    assert_eq!(left.as_array().unwrap().len(), 1);
    assert_eq!(left[0]["name"], "sibling");
    f.user
        .request("rail.restore", removed["deletion"].clone())
        .await
        .unwrap();
    assert_eq!(f.tree().await, tree);
}
