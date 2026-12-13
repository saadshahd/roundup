#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#![allow(dead_code)]
#[path = "e2e/daemon.rs"]
mod daemon;

use rpc::Client;
use serde_json::{Value, json};

async fn workstream(c: &Client, name: &str) -> String {
    c.request("rail.createWorkstream", json!({"name":name}))
        .await
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .into()
}

async fn set(
    p: &daemon::Project,
    c: &Client,
    id: &str,
    level: &str,
) -> Result<Value, rpc::RpcError> {
    c.request(
        "rail.setAlertLevel",
        json!({"project":p.dir.path(), "id":id, "level":level}),
    )
    .await
}

async fn levels(c: &Client) -> Vec<(String, Value)> {
    c.request("rail.tree", Value::Null)
        .await
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .map(|n| (n["id"].as_str().unwrap().into(), n["alert_level"].clone()))
        .collect()
}

#[tokio::test]
async fn u5501_levels_survive_reopen_restart_and_home_move() {
    let mut p = daemon::start(&[]);
    let c = p.client().await;
    let home = workstream(&c, "Home").await;
    let a = p.spawn_agent(&c).await;
    assert_eq!(levels(&c).await.last().unwrap().1, "default");
    c.request("agent.stop", json!({"id":a.id})).await.unwrap();
    let stopped = daemon::rail_tree(&c).await;
    let stopped = stopped.iter().find(|n| n.id == a.id).unwrap();
    set(&p, &c, &a.id, "quiet").await.unwrap();
    let changed = daemon::rail_tree(&c).await;
    let changed = changed.iter().find(|n| n.id == a.id).unwrap();
    assert_eq!(
        (&changed.attempt(), &changed.terminal_id()),
        (&stopped.attempt(), &stopped.terminal_id()),
        "a level write cannot resume a stopped Agent"
    );
    c.request("rail.move", json!({"id":a.id,"parent":home,"index":0}))
        .await
        .unwrap();
    assert_eq!(levels(&p.client().await).await.last().unwrap().1, "quiet");
    p.close().await;
    p.restart(&[]);
    let c = p.client().await;
    let tree = daemon::rail_tree(&c).await;
    let agent = tree.iter().find(|n| n.id == a.id).unwrap();
    assert_eq!(agent.parent.as_deref(), Some(home.as_str()));
    assert_eq!(serde_json::to_value(agent).unwrap()["alert_level"], "quiet");
    assert!(
        tree.iter().all(|n| n.terminal_id().is_none()),
        "choosing/restoring levels starts no Agent"
    );
    set(&p, &c, &a.id, "all").await.unwrap();
    p.restart(&[]);
    let c = p.client().await;
    let restarted = daemon::rail_tree(&c).await;
    let agent = restarted.iter().find(|n| n.id == a.id).unwrap();
    assert_eq!(serde_json::to_value(agent).unwrap()["alert_level"], "all");
    assert!(agent.terminal_id().is_none());
}

async fn spawn(p: &daemon::Project, c: &Client, parent: &str) -> String {
    spawn_with(c, json!({"cwd":p.dir.path(),"parent":parent})).await
}

async fn spawn_as_agent(p: &daemon::Project, c: &Client, parent: &str) -> String {
    spawn_with(c, json!({"cwd":p.dir.path(),"parent":parent,"role":"job"})).await
}

async fn spawn_with(c: &Client, params: serde_json::Value) -> String {
    c.request("agent.spawn", params).await.unwrap()["id"]
        .as_str()
        .unwrap()
        .into()
}

#[tokio::test]
async fn u5501_workstream_bulk_change_includes_its_door_and_nested_agents() {
    let p = daemon::start(&[]);
    let c = p.client().await;
    let home = workstream(&c, "Home").await;
    let outside = workstream(&c, "Outside").await;
    c.request("rail.startDoor", json!({"id":home}))
        .await
        .unwrap();
    let a = spawn(&p, &c, &home).await;
    let agent = p.client().await;
    agent
        .request(
            "daemon.identify",
            json!({"actor":{"kind":"agent","id":a,"parent":home}}),
        )
        .await
        .unwrap();
    let b = spawn_as_agent(&p, &agent, &a).await;
    let other = spawn(&p, &c, &outside).await;
    let before = daemon::rail_tree(&c).await;
    set(&p, &c, &home, "all").await.unwrap();
    for (id, level) in levels(&c).await {
        assert_eq!(
            level,
            if [&home, &a, &b].contains(&&id) {
                "all"
            } else {
                "default"
            },
            "{id}"
        );
    }
    let after = daemon::rail_tree(&c).await;
    assert_eq!(
        before
            .iter()
            .map(|n| (&n.id, n.attempt(), n.terminal_id()))
            .collect::<Vec<_>>(),
        after
            .iter()
            .map(|n| (&n.id, n.attempt(), n.terminal_id()))
            .collect::<Vec<_>>()
    );
    assert!(after.iter().any(|n| n.id == other));
}

#[tokio::test]
async fn u5501_bulk_choice_is_not_inherited_and_allows_an_agent_override() {
    let p = daemon::start(&[]);
    let c = p.client().await;
    let home = workstream(&c, "Home").await;
    c.request("rail.startDoor", json!({"id":home}))
        .await
        .unwrap();
    let a = spawn(&p, &c, &home).await;
    let moved = p.spawn_agent(&c).await;
    set(&p, &c, &home, "quiet").await.unwrap();
    let later = spawn(&p, &c, &home).await;
    c.request("rail.move", json!({"id":moved.id,"parent":home,"index":0}))
        .await
        .unwrap();
    set(&p, &c, &a, "all").await.unwrap();
    for (id, level) in levels(&c).await {
        assert_eq!(
            level,
            if id == a {
                "all"
            } else if id == later || id == moved.id {
                "default"
            } else {
                "quiet"
            },
            "{id}"
        );
    }
}

#[tokio::test]
async fn u5501_bad_level_or_project_changes_nothing() {
    let p = daemon::start(&[]);
    let c = p.client().await;
    let home = workstream(&c, "Home").await;
    let a = spawn(&p, &c, &home).await;
    set(&p, &c, &a, "quiet").await.unwrap();
    let before = levels(&c).await;
    let foreign = tempfile::tempdir().unwrap();
    for (project, level, id) in [
        (p.dir.path(), "invalid", home.as_str()),
        (foreign.path(), "all", home.as_str()),
        (p.dir.path(), "all", "999999"),
    ] {
        assert!(
            c.request(
                "rail.setAlertLevel",
                json!({"project":project,"id":id,"level":level})
            )
            .await
            .is_err()
        );
        assert_eq!(levels(&c).await, before);
    }
}

#[tokio::test]
async fn u5501_an_empty_workstream_cannot_set_a_future_doors_level() {
    let p = daemon::start(&[]);
    let c = p.client().await;
    let home = workstream(&c, "Empty").await;
    set(&p, &c, &home, "quiet").await.unwrap();
    c.request("rail.startDoor", json!({"id":home}))
        .await
        .unwrap();
    assert_eq!(levels(&c).await, [(home, json!("default"))]);
}
