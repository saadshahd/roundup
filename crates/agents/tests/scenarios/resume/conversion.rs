use super::*;
use contracts::agent::NodeKind;
use rpc::Module;

async fn make(f: &Fixture, id: &str) -> Result<RailNode, rpc::RpcError> {
    let node = f.call("agent.makeWorkstream", json!({"id": id})).await?;
    Ok(serde_json::from_value(node).unwrap())
}

#[tokio::test]
async fn a5214a_the_agent_becomes_a_workstream_with_its_conversation() {
    let f = Fixture::running("sleep 30");
    let agent = exited_with_conversation(&f, CONVERSATION).await;
    let node = make(&f, &agent.id).await.unwrap();
    assert_eq!(node.kind(), NodeKind::Workstream);
    assert_eq!(
        (&node.id, &node.name, &node.parent, node.order),
        (&agent.id, &agent.name, &agent.parent, agent.order)
    );
    assert!(node.can_resume(), "the conversation is the Door's");
    let child = f.spawn(Some(&node.id), None).await.unwrap();
    assert_eq!(child.parent.as_deref(), Some(node.id.as_str()));
}

#[tokio::test]
async fn a5214a_a_running_agent_restarts_once_on_its_conversation() {
    let f = Arc::new(Fixture::running(
        r#"echo "$@" >> "$(dirname "$0")/argv.txt"; sleep 30"#,
    ));
    let agent = f.spawn(None, None).await.unwrap();
    f.session_start(&agent.id, CONVERSATION, "startup")
        .await
        .unwrap();
    let pending = {
        let (f, id) = (Arc::clone(&f), agent.id.clone());
        tokio::spawn(async move { make(&f, &id).await })
    };
    f.until_attempt_changed(&agent.id, agent.attempt().unwrap().as_str())
        .await;
    f.session_start(&agent.id, CONVERSATION, "resume")
        .await
        .unwrap();
    let node = pending.await.unwrap().unwrap();
    assert_eq!(node.kind(), NodeKind::Workstream);
    assert!(until_resumed(&f).await.contains("--resume"));
    assert_eq!(f.terminals.list().await.len(), 2, "one launch");
}

#[tokio::test]
async fn a5214a_an_exited_agent_converts_without_starting() {
    let f = Arc::new(Fixture::running("sleep 30"));
    let agent = exited_with_conversation(&f, CONVERSATION).await;
    let node = make(&f, &agent.id).await.unwrap();
    assert_eq!(f.terminals.list().await.len(), 1, "no launch");
    let resumed = resume_in_mode(&f, &node, Some("normal")).await;
    assert_eq!(resumed.id, agent.id);
}

#[tokio::test]
async fn a5214a_other_nodes_are_refused_unchanged() {
    let f = Fixture::running("sleep 30");
    let ws = f.workstream("work", None).await;
    let child = f.spawn(Some(&ws), None).await.unwrap();
    f.session_start(&child.id, CONVERSATION, "startup")
        .await
        .unwrap();
    let fresh = f.spawn(None, None).await.unwrap();
    for id in [&ws, &child.id, &fresh.id] {
        let err = make(&f, id).await.unwrap_err();
        assert_eq!(err.code, code::CONFLICT, "{id}");
    }
    let tree = f.tree().await;
    assert_eq!(
        tree.iter().find(|n| n.id == child.id).unwrap().kind(),
        NodeKind::Agent
    );
    assert_eq!(
        tree.iter().find(|n| n.id == fresh.id).unwrap().kind(),
        NodeKind::Agent
    );
}

async fn lean_child(f: &Fixture, lead: &str, extra: Value) -> RailNode {
    let mut ctx = f.ctx();
    ctx.actor = contracts::Actor {
        kind: contracts::ActorKind::Agent,
        id: lead.to_owned(),
        parent: None,
    };
    let mut params = json!({"cwd": f.dir.path(), "parent": lead, "role": "job"});
    params
        .as_object_mut()
        .unwrap()
        .extend(extra.as_object().unwrap().clone());
    serde_json::from_value(f.agents.call(&ctx, "agent.spawn", params).await.unwrap()).unwrap()
}

fn lean(f: &Fixture, id: &str) -> Value {
    let text = std::fs::read(f.dir.path().join("agents").join(format!("{id}.lean.json")));
    serde_json::from_slice(&text.unwrap()).unwrap()
}

async fn save(f: &Fixture, id: &str, name: &str) -> Result<RailNode, rpc::RpcError> {
    let node = f
        .call("agent.saveAsMode", json!({"id": id, "name": name}))
        .await?;
    Ok(serde_json::from_value(node).unwrap())
}

#[tokio::test]
async fn a5214b_the_mode_holds_the_agents_brief_tools_extras_and_model() {
    let f = Fixture::running("sleep 30");
    let lead = f.spawn(None, None).await.unwrap();
    let agent = lean_child(
        &f,
        &lead.id,
        json!({"model": "opus", "scout": true,
               "order": {"kind":"work","ask":"audit the parser","limits":[]}}),
    )
    .await;
    let mode = save(&f, &agent.id, " Parser audit ").await.unwrap();
    assert_eq!(mode.kind(), NodeKind::Agent);
    assert_eq!(mode.name, "Parser audit");
    assert_eq!(mode.parent, None);
    assert_eq!(mode.mode_prompt().as_deref(), Some("audit the parser"));
    assert_eq!(mode.model(), agent.model());
    assert_eq!(mode.effort(), agent.effort());
    assert_eq!(lean(&f, &mode.id), lean(&f, &agent.id));
    assert_eq!(lean(&f, &mode.id)["scout"], true);
}

#[tokio::test]
async fn a5214b_the_agent_is_unchanged() {
    let f = Fixture::running("sleep 30");
    let lead = f.spawn(None, None).await.unwrap();
    let agent = lean_child(&f, &lead.id, json!({})).await;
    f.session_start(&agent.id, CONVERSATION, "startup")
        .await
        .unwrap();
    let before = f.tree().await.into_iter().find(|n| n.id == agent.id);
    save(&f, &agent.id, "Mode").await.unwrap();
    let after = f.tree().await.into_iter().find(|n| n.id == agent.id);
    assert_eq!(before, after);
}

#[tokio::test]
async fn a5214b_a_bad_name_or_a_foreign_agent_creates_nothing() {
    let f = Fixture::running("sleep 30");
    let lead = f.spawn(None, None).await.unwrap();
    let agent = lean_child(&f, &lead.id, json!({})).await;
    let count = f.tree().await.len();
    let err = save(&f, &agent.id, "  ").await.unwrap_err();
    assert_eq!(err.code, code::INVALID_PARAMS);
    let foreign = f.spawn(None, None).await.unwrap();
    let err = save(&f, &foreign.id, "Mode").await.unwrap_err();
    assert_eq!(err.code, code::CONFLICT);
    assert_eq!(f.tree().await.len(), count + 1, "only the foreign Agent");
}

fn flags(tree: &[RailNode], id: &str) -> (bool, bool) {
    let node = tree.iter().find(|n| n.id == id).expect("node");
    (node.can_make_workstream(), node.can_save_as_mode())
}

#[tokio::test]
async fn a5287_the_flags_follow_the_method_guards() {
    let f = Fixture::running("sleep 30");
    let lead = f.spawn(None, None).await.unwrap();
    let lean = lean_child(&f, &lead.id, json!({})).await;
    let hand = f.spawn(None, None).await.unwrap();
    assert_eq!(flags(&f.tree().await, &hand.id), (false, false));
    assert_eq!(flags(&f.tree().await, &lean.id), (false, true));
    f.session_start(&hand.id, CONVERSATION, "startup")
        .await
        .unwrap();
    assert_eq!(
        flags(&f.tree().await, &hand.id),
        (true, false),
        "the saved conversation turns it on in the next update"
    );
    let ws = f.workstream("work", None).await;
    let child = f.spawn(Some(&ws), None).await.unwrap();
    f.session_start(&child.id, CONVERSATION, "startup")
        .await
        .unwrap();
    let tree = f.tree().await;
    assert_eq!(flags(&tree, &ws), (false, false));
    assert_eq!(flags(&tree, &child.id), (false, false));
}

#[tokio::test]
async fn a5287_a_flag_is_true_exactly_when_the_method_is_accepted() {
    let f = Arc::new(Fixture::running("sleep 30"));
    let lead = f.spawn(None, None).await.unwrap();
    let lean = lean_child(&f, &lead.id, json!({})).await;
    let bare = f.spawn(None, None).await.unwrap();
    let exited = exited_with_conversation(&f, CONVERSATION).await;
    let running = f.spawn(None, None).await.unwrap();
    f.session_start(&running.id, CONVERSATION, "startup")
        .await
        .unwrap();
    let ws = f.workstream("work", None).await;
    let child = f.spawn(Some(&ws), None).await.unwrap();
    f.session_start(&child.id, CONVERSATION, "startup")
        .await
        .unwrap();
    let tree = f.tree().await;
    let ids = [
        &lead.id,
        &lean.id,
        &bare.id,
        &exited.id,
        &running.id,
        &ws,
        &child.id,
    ];
    for id in ids {
        let (can_make, can_save) = flags(&tree, id);
        let saved = save(&f, id, "Mode").await;
        assert_eq!(saved.is_ok(), can_save, "saveAsMode {id}");
        if let Err(err) = saved {
            assert_eq!(err.code, code::CONFLICT, "{id}");
        }
        let made = if can_make && id == &running.id {
            let pending = {
                let (f, id) = (Arc::clone(&f), id.clone());
                tokio::spawn(async move { make(&f, &id).await })
            };
            f.until_attempt_changed(id, running.attempt().unwrap().as_str())
                .await;
            f.session_start(id, CONVERSATION, "resume").await.unwrap();
            pending.await.unwrap()
        } else {
            make(&f, id).await
        };
        assert_eq!(made.is_ok(), can_make, "makeWorkstream {id}");
        if let Err(err) = made {
            assert_eq!(err.code, code::CONFLICT, "{id}");
        }
    }
}
