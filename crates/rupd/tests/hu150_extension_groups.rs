use crate::ep12_extension_mode_node::Fx;
use serde_json::{Value, json};

fn group(key: &str, name: &str) -> Value {
    json!({"key": key, "name": name})
}

fn find<'a>(tree: &'a [Value], id: &Value) -> &'a Value {
    tree.iter().find(|n| n["id"] == *id).unwrap()
}

async fn groups_of(fx: &Fx) -> Vec<Value> {
    fx.daemon
        .tree()
        .await
        .into_iter()
        .filter(|node| node["kind"] == "group")
        .collect()
}

const USES: &[&str] = &["panel", "agents.place"];

#[tokio::test]
async fn hu150_agents_with_one_key_share_a_group() {
    let fx = Fx::start(&[("hum", USES)]).await;
    fx.granted("hum", USES).await;
    let a = fx
        .spawn_as("hum", &json!({"group": group("1512", "#1512 Fix login")}))
        .await;
    let b = fx
        .spawn_as("hum", &json!({"group": group("1512", "#1512 Fix login")}))
        .await;
    let c = fx
        .spawn_as("hum", &json!({"group": group("7", "#7 Other")}))
        .await;
    for started in [&a, &b, &c] {
        assert!(started["error"].is_null(), "{started}");
    }
    let tree = fx.daemon.tree().await;
    let groups = groups_of(&fx).await;
    assert_eq!(groups.len(), 2, "{groups:?}");
    assert_eq!(
        find(&tree, &a["id"])["parent"],
        find(&tree, &b["id"])["parent"]
    );
    assert_ne!(
        find(&tree, &a["id"])["parent"],
        find(&tree, &c["id"])["parent"]
    );
    let shared = groups
        .iter()
        .find(|g| g["id"] == find(&tree, &a["id"])["parent"])
        .unwrap();
    assert_eq!(shared["name"], "#1512 Fix login");
}

#[tokio::test]
async fn hu150_the_tree_has_a_group_between_mode_and_agents() {
    let fx = Fx::start(&[("hum", USES)]).await;
    fx.granted("hum", USES).await;
    let a = fx
        .spawn_as("hum", &json!({"group": group("1512", "#1512 Fix login")}))
        .await;
    let tree = fx.daemon.tree().await;
    let groups = groups_of(&fx).await;
    assert_eq!(groups[0]["parent"], "ext:hum");
    assert_eq!(find(&tree, &a["id"])["parent"], groups[0]["id"]);
    let at = |id: &Value| tree.iter().position(|n| n["id"] == *id).unwrap();
    assert!(at(&json!("ext:hum")) < at(&groups[0]["id"]));
    assert!(at(&groups[0]["id"]) < at(&a["id"]));
}

#[tokio::test]
async fn hu150_group_from_another_caller_changes_nothing() {
    let fx = Fx::start(&[("hum", &["panel"])]).await;
    fx.hello_granted("hum", &["panel"]).await;
    let without_grant = fx
        .spawn_as("hum", &json!({"group": group("1", "#1 A")}))
        .await;
    assert!(without_grant["error"].is_null(), "{without_grant}");
    let user = fx
        .daemon
        .user()
        .await
        .request(
            "agent.spawn",
            json!({"cwd": fx.project, "prompt": "p", "group": group("1", "#1 A")}),
        )
        .await
        .unwrap();
    let tree = fx.daemon.tree().await;
    assert!(groups_of(&fx).await.is_empty());
    assert!(find(&tree, &without_grant["id"])["parent"].is_null());
    assert!(find(&tree, &user["id"])["parent"].is_null());
}

#[tokio::test]
async fn hu150_a_group_survives_a_restart() {
    let mut fx = Fx::start(&[("hum", USES)]).await;
    fx.granted("hum", USES).await;
    let a = fx
        .spawn_as("hum", &json!({"group": group("1512", "#1512 Fix login")}))
        .await;
    fx.restart().await;
    let tree = fx.daemon.tree().await;
    let groups = groups_of(&fx).await;
    assert_eq!(groups.len(), 1, "{groups:?}");
    assert_eq!(groups[0]["name"], "#1512 Fix login");
    assert_eq!(find(&tree, &a["id"])["parent"], groups[0]["id"]);
}

#[tokio::test]
async fn hu150_a_moved_agent_stays_moved() {
    let fx = Fx::start(&[("hum", USES)]).await;
    fx.granted("hum", USES).await;
    let a = fx
        .spawn_as("hum", &json!({"group": group("1512", "#1512 Fix login")}))
        .await;
    let b = fx
        .spawn_as("hum", &json!({"group": group("1512", "#1512 Fix login")}))
        .await;
    fx.daemon
        .user()
        .await
        .request(
            "rail.move",
            json!({"id": a["id"], "parent": null, "index": 0}),
        )
        .await
        .unwrap();
    let tree = fx.daemon.tree().await;
    assert!(find(&tree, &a["id"])["parent"].is_null(), "{tree:?}");
    assert_eq!(
        find(&tree, &b["id"])["parent"],
        groups_of(&fx).await[0]["id"]
    );
}

#[tokio::test]
async fn hu150_a_group_with_no_shown_agent_is_not_listed() {
    let fx = Fx::start(&[("hum", USES)]).await;
    fx.granted("hum", USES).await;
    let a = fx
        .spawn_as("hum", &json!({"group": group("1512", "#1512 Fix login")}))
        .await;
    assert_eq!(groups_of(&fx).await.len(), 1);
    fx.daemon
        .user()
        .await
        .request(
            "agent.setVisibility",
            json!({"id": a["id"], "visibility": "internal"}),
        )
        .await
        .unwrap();
    assert!(groups_of(&fx).await.is_empty());
}

#[tokio::test]
async fn hu150_the_user_cannot_rename_or_remove_an_extensions_group() {
    let fx = Fx::start(&[("hum", USES)]).await;
    fx.granted("hum", USES).await;
    fx.spawn_as("hum", &json!({"group": group("1512", "#1512 Fix login")}))
        .await;
    let id = groups_of(&fx).await[0]["id"].clone();
    let user = fx.daemon.user().await;
    let renamed = user
        .request("rail.rename", json!({"id": id, "name": "mine"}))
        .await;
    let removed = user.request("rail.remove", json!({"id": id})).await;
    assert!(renamed.is_err() && removed.is_err());
    assert_eq!(groups_of(&fx).await[0]["name"], "#1512 Fix login");
}

#[tokio::test]
async fn hu150_a_group_is_the_same_on_both_engines() {
    let fx = Fx::start(&[("hum", USES)]).await;
    fx.granted("hum", USES).await;
    let claude = fx
        .spawn_as("hum", &json!({"group": group("1512", "#1512 Fix login")}))
        .await;
    let agy = fx
        .spawn_as(
            "hum",
            &json!({"engine": "agy", "group": group("1512", "#1512 Fix login")}),
        )
        .await;
    assert!(agy["error"].is_null(), "{agy}");
    let tree = fx.daemon.tree().await;
    let groups = groups_of(&fx).await;
    assert_eq!(groups.len(), 1, "{groups:?}");
    assert_eq!(find(&tree, &claude["id"])["parent"], groups[0]["id"]);
    assert_eq!(find(&tree, &agy["id"])["parent"], groups[0]["id"]);
}

async fn spawn_grouped(fx: &Fx, key: &str) -> Value {
    fx.spawn_as("hum", &json!({"group": group(key, "#1 G")}))
        .await
}

fn entries(fx: &Fx) -> usize {
    fx.groups_record().as_object().map_or(0, |o| o.len())
}

#[tokio::test]
async fn hu164_a_deleted_agent_leaves_no_entry() {
    let fx = Fx::start(&[("hum", USES)]).await;
    fx.granted("hum", USES).await;
    let a = spawn_grouped(&fx, "1").await;
    let b = spawn_grouped(&fx, "1").await;
    assert_eq!(entries(&fx), 2);
    fx.daemon
        .user()
        .await
        .request("rail.remove", json!({"id": a["id"]}))
        .await
        .unwrap();
    let record = fx.groups_record();
    assert_eq!(entries(&fx), 1, "{record}");
    assert!(record.get(b["id"].as_str().unwrap()).is_some());
}

#[tokio::test]
async fn hu164_a_closed_agent_leaves_no_entry() {
    let fx = Fx::start(&[("hum", USES)]).await;
    fx.granted("hum", USES).await;
    let a = spawn_grouped(&fx, "1").await;
    spawn_grouped(&fx, "1").await;
    fx.daemon
        .user()
        .await
        .request("agent.stop", json!({"id": a["id"]}))
        .await
        .unwrap();
    assert_eq!(entries(&fx), 1, "{}", fx.groups_record());
}

#[tokio::test]
async fn hu164_many_spawned_then_deleted_leave_the_file_empty() {
    let fx = Fx::start(&[("hum", USES)]).await;
    fx.granted("hum", USES).await;
    let user = fx.daemon.user().await;
    for n in 0..50 {
        let a = spawn_grouped(&fx, &(n % 5).to_string()).await;
        user.request("rail.remove", json!({"id": a["id"]}))
            .await
            .unwrap();
    }
    assert_eq!(entries(&fx), 0, "{}", fx.groups_record());
}

#[tokio::test]
async fn hu164_removing_one_entry_keeps_the_others() {
    let fx = Fx::start(&[("hum", USES)]).await;
    fx.granted("hum", USES).await;
    let a = spawn_grouped(&fx, "1").await;
    let b = spawn_grouped(&fx, "1").await;
    fx.daemon
        .user()
        .await
        .request("rail.remove", json!({"id": a["id"]}))
        .await
        .unwrap();
    let tree = fx.daemon.tree().await;
    assert_eq!(
        find(&tree, &b["id"])["parent"],
        groups_of(&fx).await[0]["id"]
    );
}

#[tokio::test]
async fn hu164_a_removed_entry_stays_removed_after_a_restart() {
    let mut fx = Fx::start(&[("hum", USES)]).await;
    fx.granted("hum", USES).await;
    let a = spawn_grouped(&fx, "1").await;
    spawn_grouped(&fx, "1").await;
    fx.daemon
        .user()
        .await
        .request("rail.remove", json!({"id": a["id"]}))
        .await
        .unwrap();
    fx.restart().await;
    assert_eq!(entries(&fx), 1, "{}", fx.groups_record());
}

async fn remove_selection(fx: &Fx, ids: &[&Value]) -> Value {
    fx.daemon
        .user()
        .await
        .request("rail.removeSelection", json!({"ids": ids}))
        .await
        .unwrap()
}

#[tokio::test]
async fn hu165_a_deleted_selection_leaves_no_entries() {
    let fx = Fx::start(&[("hum", USES)]).await;
    fx.granted("hum", USES).await;
    let a = spawn_grouped(&fx, "1").await;
    let b = spawn_grouped(&fx, "1").await;
    let c = spawn_grouped(&fx, "1").await;
    remove_selection(&fx, &[&a["id"], &b["id"]]).await;
    let record = fx.groups_record();
    assert_eq!(entries(&fx), 1, "{record}");
    assert!(record.get(c["id"].as_str().unwrap()).is_some());
}

#[tokio::test]
async fn hu165_a_mixed_selection_removes_only_existing_entries() {
    let fx = Fx::start(&[("hum", USES)]).await;
    fx.granted("hum", USES).await;
    let a = spawn_grouped(&fx, "1").await;
    let b = spawn_grouped(&fx, "1").await;
    let plain = fx.spawn_as("hum", &json!({})).await;
    remove_selection(&fx, &[&a["id"], &plain["id"]]).await;
    let record = fx.groups_record();
    assert_eq!(entries(&fx), 1, "{record}");
    assert!(record.get(b["id"].as_str().unwrap()).is_some());
}

#[tokio::test]
async fn hu165_a_failed_deletion_keeps_its_entry() {
    let fx = Fx::start(&[("hum", USES)]).await;
    fx.granted("hum", USES).await;
    let a = spawn_grouped(&fx, "1").await;
    let b = spawn_grouped(&fx, "1").await;
    let missing = json!("no-such-agent");
    let _ = fx
        .daemon
        .user()
        .await
        .request("rail.removeSelection", json!({"ids": [a["id"], missing]}))
        .await;
    let tree = fx.daemon.tree().await;
    let present = [&a, &b]
        .iter()
        .filter(|agent| tree.iter().any(|n| n["id"] == agent["id"]))
        .count();
    assert!(present >= 1);
    assert_eq!(entries(&fx), present, "{}", fx.groups_record());
}

#[tokio::test]
async fn hu165_a_removed_selection_stays_removed_after_a_restart() {
    let mut fx = Fx::start(&[("hum", USES)]).await;
    fx.granted("hum", USES).await;
    let a = spawn_grouped(&fx, "1").await;
    spawn_grouped(&fx, "1").await;
    remove_selection(&fx, &[&a["id"]]).await;
    fx.restart().await;
    assert_eq!(entries(&fx), 1, "{}", fx.groups_record());
}
