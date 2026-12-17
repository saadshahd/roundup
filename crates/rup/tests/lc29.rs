#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#![allow(dead_code)]

#[path = "e2e/daemon.rs"]
mod daemon;

use contracts::agent::RailNode;
use contracts::{Actor, ActorKind, IdentifyParams};
use daemon::{Project, start};
use rpc::{Client, code};
use serde_json::{Value, json};

async fn codex_parent() -> (Project, Client, RailNode) {
    let log = tempfile::tempdir().unwrap().keep().join("launches");
    let project = start(&[("FAKE_CODEX_LAUNCH_LOG", log.to_str().unwrap())]);
    let user = project.client().await;
    let cwd = project.dir.path().to_string_lossy().into_owned();
    let node = user
        .request("agent.spawn", json!({ "cwd": cwd, "engine": "codex" }))
        .await
        .unwrap();
    let node: RailNode = serde_json::from_value(node).unwrap();
    let parent = project.client().await;
    parent
        .request(
            "daemon.identify",
            IdentifyParams {
                actor: Actor {
                    kind: ActorKind::Agent,
                    id: node.id.clone(),
                    parent: None,
                },
            },
        )
        .await
        .unwrap();
    (project, parent, node)
}

async fn child(
    project: &Project,
    parent: &Client,
    extra: Value,
) -> Result<RailNode, rpc::RpcError> {
    let mut params = json!({ "cwd": project.dir.path(), "role": "job" });
    params
        .as_object_mut()
        .unwrap()
        .extend(extra.as_object().unwrap().clone());
    let node = parent.request("agent.spawn", params).await?;
    Ok(serde_json::from_value(node).unwrap())
}

#[tokio::test]
async fn i19_a_non_scout_still_inherits_the_parent_engine() {
    let (project, parent, _) = codex_parent().await;
    let node = child(&project, &parent, json!({})).await.unwrap();
    assert_eq!(node.engine().as_deref(), Some("codex"));
}

async fn set_agent_engine(project: &Project, engine: &str) {
    project
        .client()
        .await
        .request(
            "project.setModels",
            json!({ "roles": [{ "role": "subagent", "engine": engine, "model": null, "effort": null }] }),
        )
        .await
        .unwrap();
}

#[tokio::test]
async fn i19_a_scout_with_no_engine_starts_on_the_project_default() {
    let (project, parent, _) = codex_parent().await;
    set_agent_engine(&project, "claude-code").await;
    let node = child(&project, &parent, json!({ "scout": true }))
        .await
        .unwrap();
    assert_eq!(node.engine().as_deref(), Some("claude-code"));
}

#[tokio::test]
async fn i19_a_scout_on_an_incapable_default_names_capable_engines() {
    let (project, parent, _) = codex_parent().await;
    set_agent_engine(&project, "codex").await;
    let before = daemon::rail_tree(&parent).await.len();
    let refused = child(&project, &parent, json!({ "scout": true }))
        .await
        .unwrap_err();
    assert_eq!(refused.code, code::INVALID_PARAMS);
    assert!(refused.message.contains("codex") && refused.message.contains("claude-code"));
    assert_eq!(daemon::rail_tree(&parent).await.len(), before);
}

#[tokio::test]
async fn i19_a_scout_on_an_explicit_incapable_engine_names_capable_engines() {
    let (project, parent, _) = codex_parent().await;
    let refused = child(
        &project,
        &parent,
        json!({ "scout": true, "engine": "codex" }),
    )
    .await
    .unwrap_err();
    assert_eq!(refused.code, code::INVALID_PARAMS);
    assert!(refused.message.contains("codex") && refused.message.contains("claude-code"));
}

#[tokio::test]
async fn lc29_an_explicit_or_role_engine_wins_over_the_parent() {
    let (project, parent, _) = codex_parent().await;
    let node = child(&project, &parent, json!({ "engine": "claude-code" }))
        .await
        .unwrap();
    assert_eq!(node.engine().as_deref(), Some("claude-code"));
    let user = project.client().await;
    user.request(
        "project.setModels",
        json!({ "roles": [{ "role": "subagent", "engine": "claude-code", "model": null, "effort": null }] }),
    )
    .await
    .unwrap();
    let node = child(&project, &parent, json!({ "scout": true }))
        .await
        .unwrap();
    assert_eq!(node.engine().as_deref(), Some("claude-code"));
}
