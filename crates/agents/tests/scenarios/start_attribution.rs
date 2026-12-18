use crate::common::Fixture;
use serde_json::json;

fn attribution(agent: &str) -> serde_json::Value {
    json!({
        "project": "source-project-stable-id",
        "agent": agent,
        "project_name": "Source project",
        "agent_name": "Source builder"
    })
}

#[tokio::test]
async fn a5765e_workstream_and_mode_attribution_survive_stop_and_reopen() {
    for prompt in [None, Some("Saved Mode prompt")] {
        let f = Fixture::new();
        let source = attribution("1");
        let created = if let Some(prompt) = prompt {
            f.call(
                "agent.createMode",
                json!({"name":"Target work","prompt":prompt,"start_attribution":source}),
            )
            .await
            .unwrap()
        } else {
            let workstream = f
                .call(
                    "rail.createWorkstream",
                    json!({"name":"Target work","start_attribution":source}),
                )
                .await
                .unwrap();
            f.call("rail.startDoor", json!({"id":workstream["id"]}))
                .await
                .unwrap()
        };
        assert_eq!(created["start_attribution"], source);
        f.call("agent.stop", json!({"id": created["id"]}))
            .await
            .unwrap();
        let f = f.reopen();
        let read = f.call("rail.tree", serde_json::Value::Null).await.unwrap();
        let node = read
            .as_array()
            .unwrap()
            .iter()
            .find(|n| n["id"] == created["id"])
            .unwrap();
        assert_eq!(node["start_attribution"], source);
        assert_eq!(node["mode_prompt"], json!(prompt));
    }
}

#[tokio::test]
async fn a5765e_agent_attribution_survives_stop_and_reopen() {
    let f = Fixture::new();
    let source = attribution("1");
    let created = f
        .call(
            "agent.spawn",
            json!({
                "cwd": f.dir.path(), "name": "Target Agent", "start_attribution": source
            }),
        )
        .await
        .unwrap();
    assert_eq!(created["start_attribution"], source);
    f.call("agent.stop", json!({"id": created["id"]}))
        .await
        .unwrap();
    let f = f.reopen();
    let nodes = f.call("rail.tree", serde_json::Value::Null).await.unwrap();
    let node = nodes
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["id"] == created["id"])
        .unwrap();
    assert_eq!(node["start_attribution"], source);
    assert!(node["terminal_id"].is_null());
}

#[tokio::test]
async fn a5765e_colliding_source_id_grants_no_local_authority() {
    let f = Fixture::new();
    let local = f.spawn(None, None).await.unwrap();
    for method in ["agent.spawn", "rail.createWorkstream"] {
        let created = f.call(method, json!({
            "cwd": f.dir.path(), "name": "Foreign work", "start_attribution": attribution(&local.id)
        })).await.unwrap();
        assert!(created["parent"].is_null());
    }
}

#[tokio::test]
async fn a5765e_ordinary_add_has_no_foreign_attribution() {
    let f = Fixture::new();
    for method in ["agent.spawn", "rail.createWorkstream"] {
        let created = f
            .call(method, json!({"cwd": f.dir.path(), "name": "Ordinary"}))
            .await
            .unwrap();
        let tree = f.call("rail.tree", serde_json::Value::Null).await.unwrap();
        let node = tree
            .as_array()
            .unwrap()
            .iter()
            .find(|node| node["id"] == created["id"])
            .unwrap();
        assert!(node.get("start_attribution").is_none());
    }
}

#[tokio::test]
async fn a5765c_an_agent_may_send_attribution_but_a_malformed_one_creates_nothing() {
    use contracts::{Actor, ActorKind};
    use rpc::{Module, code};
    let f = Fixture::new();
    let local = f.spawn(None, None).await.unwrap();
    let before = f.tree().await;
    let launches = f.terminals.list().await.len();
    let mut ctx = f.ctx();
    ctx.actor = Actor {
        kind: ActorKind::Agent,
        id: local.base.id,
        parent: None,
    };
    for input in [serde_json::Value::Null, json!({"agent": "forged"})] {
        let error = f
            .agents
            .call(
                &ctx,
                "rail.createWorkstream",
                json!({"name": "Forged", "start_attribution": input}),
            )
            .await
            .unwrap_err();
        assert_eq!(error.code, code::INVALID_PARAMS, "{error}");
        assert_eq!(f.tree().await.len(), before.len());
        assert_eq!(f.terminals.list().await.len(), launches);
    }
    let sent = f
        .agents
        .call(
            &ctx,
            "rail.createWorkstream",
            json!({"name": "Sent", "start_attribution": attribution("sent")}),
        )
        .await
        .unwrap();
    assert_eq!(sent["start_attribution"], attribution("sent"));
}
