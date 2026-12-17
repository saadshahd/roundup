use serde_json::json;

use crate::common::Fixture;

async fn later(f: &Fixture, ids: &[&str], later: bool) -> Result<serde_json::Value, rpc::RpcError> {
    f.call("rail.setLater", json!({"ids": ids, "later": later}))
        .await
}

fn flag(tree: &[contracts::agent::RailNode], id: &str) -> bool {
    tree.iter().find(|n| n.id == id).unwrap().base.later
}

#[tokio::test]
async fn rlt1_setlater_stores_the_flag_on_a_root_node_and_clears_it() {
    let f = Fixture::running("sleep 30");
    let group = f.workstream("alpha", None).await;
    let agent = f.spawn(None, None).await.unwrap().base.id;
    let other = f.spawn(None, None).await.unwrap().base.id;
    let before = f.tree().await;
    later(&f, &[&group, &agent], true).await.unwrap();
    let tree = f.tree().await;
    assert!(flag(&tree, &group) && flag(&tree, &agent) && !flag(&tree, &other));
    for id in [&group, &agent] {
        let (a, b) = (
            before.iter().find(|n| &n.id == id).unwrap(),
            tree.iter().find(|n| &n.id == id).unwrap(),
        );
        assert_eq!((a.parent.clone(), a.order), (b.parent.clone(), b.order));
    }
    later(&f, &[&agent], false).await.unwrap();
    let tree = f.tree().await;
    assert!(flag(&tree, &group) && !flag(&tree, &agent));
}

#[tokio::test]
async fn rlt1_setlater_refuses_a_non_root_node_and_an_extension_and_moves_nothing() {
    let f = Fixture::running("sleep 30");
    let root = f.workstream("alpha", None).await;
    let child = f.spawn(Some(&root), None).await.unwrap().base.id;
    let err = later(&f, &[&root, &child], true).await.unwrap_err();
    assert_eq!(err.code, rpc::code::INVALID_PARAMS);
    assert!(err.message.contains(&child), "{err}");
    let err = later(&f, &[&root, "ext:echo"], true).await.unwrap_err();
    assert_eq!(err.code, rpc::code::INVALID_PARAMS);
    assert!(err.message.contains("ext:echo"), "{err}");
    let tree = f.tree().await;
    assert!(!flag(&tree, &root) && !flag(&tree, &child));
}

#[tokio::test]
async fn rlt3_the_move_changes_only_the_later_field() {
    let f = Fixture::running("sleep 30");
    let id = f.spawn(None, None).await.unwrap().base.id;
    let before = f.tree().await;
    later(&f, &[&id], true).await.unwrap();
    let mut after = f.tree().await;
    assert!(flag(&after, &id));
    for node in &mut after {
        node.base.later = false;
    }
    assert_eq!(before, after);
}
