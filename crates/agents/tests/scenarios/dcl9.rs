use contracts::{Actor, ActorKind};
use rpc::{Ctx, Module, RpcError, code};
use serde_json::{Value, json};

use crate::common::Fixture;

async fn spawn_as_agent(
    f: &Fixture,
    by: &str,
    extra: Value,
) -> Result<contracts::agent::RailNode, RpcError> {
    let mut ctx: Ctx = f.ctx();
    ctx.actor = Actor {
        kind: ActorKind::Agent,
        id: by.to_owned(),
        parent: None,
    };
    let mut params =
        json!({"cwd": f.dir.path(), "order": {"kind": "work", "ask": "ask", "limits": []}});
    params
        .as_object_mut()
        .unwrap()
        .extend(extra.as_object().unwrap().clone());
    let node = f.agents.call(&ctx, "agent.spawn", params).await?;
    Ok(serde_json::from_value(node).unwrap())
}

async fn role_of(f: &Fixture, id: &str) -> Value {
    f.call("agent.spawnPrompt", json!({"id": id}))
        .await
        .unwrap()["role"]
        .clone()
}

#[tokio::test]
async fn dcl9_spawn_requires_and_persists_job_or_consult() {
    let f = Fixture::new();
    let door = f.spawn(None, None).await.unwrap().base.id;

    for refused in [json!({}), json!({"role": "worker"}), json!({"role": null})] {
        let err = spawn_as_agent(&f, &door, refused).await.unwrap_err();
        assert_eq!(err.code, code::INVALID_PARAMS);
    }
    assert_eq!(f.tree().await.len(), 1, "a refused spawn leaves no node");

    let job = spawn_as_agent(&f, &door, json!({"role": "job"}))
        .await
        .unwrap()
        .base
        .id;
    let consult = spawn_as_agent(&f, &door, json!({"role": "consult"}))
        .await
        .unwrap()
        .base
        .id;
    assert_eq!(role_of(&f, &job).await, json!("job"));
    assert_eq!(role_of(&f, &consult).await, json!("consult"));

    let f = f.reopen();
    assert_eq!(role_of(&f, &job).await, json!("job"));
    assert_eq!(role_of(&f, &consult).await, json!("consult"));

    let own = f.spawn(None, None).await.unwrap().base.id;
    assert_eq!(role_of(&f, &own).await, Value::Null);
    let err = f
        .call(
            "agent.spawn",
            json!({"cwd": f.dir.path(), "parent": null, "role": "job"}),
        )
        .await
        .unwrap_err();
    assert_eq!(err.code, code::INVALID_PARAMS);
}

fn reports(of: &[(&str, Vec<&str>)]) -> impl Fn(&str) -> Result<Vec<String>, RpcError> + use<> {
    let of: Vec<(String, Vec<String>)> = of
        .iter()
        .map(|(id, attempts)| {
            (
                (*id).to_owned(),
                attempts.iter().map(|a| (*a).to_owned()).collect(),
            )
        })
        .collect();
    move |id| {
        Ok(of
            .iter()
            .find(|(agent, _)| agent == id)
            .map(|(_, attempts)| attempts.clone())
            .unwrap_or_default())
    }
}

#[tokio::test]
async fn dcl9_idle_job_without_report_is_actionable_consult_idle_is_rest() {
    let f = Fixture::new();
    let door = f.spawn(None, None).await.unwrap().base.id;
    let job = spawn_as_agent(&f, &door, json!({"role": "job"}))
        .await
        .unwrap()
        .base
        .id;
    let consult = spawn_as_agent(&f, &door, json!({"role": "consult"}))
        .await
        .unwrap()
        .base
        .id;
    let attempt = f.attempt(&job).await;

    let none = reports(&[]);
    let stop = f
        .agents
        .idle_stop(&job, &none)
        .unwrap()
        .expect("a stop fact");
    assert_eq!(
        (stop.agent.as_str(), stop.attempt.as_str()),
        (job.as_str(), attempt.as_str())
    );
    assert_eq!(f.agents.idle_stop(&job, &none).unwrap(), Some(stop));

    assert_eq!(f.agents.idle_stop(&consult, &none).unwrap(), None);
    assert_eq!(f.agents.idle_stop(&door, &none).unwrap(), None);

    let earlier = reports(&[(job.as_str(), vec!["0"])]);
    assert!(f.agents.idle_stop(&job, &earlier).unwrap().is_some());
    let current = reports(&[(job.as_str(), vec![attempt.as_str()])]);
    assert_eq!(f.agents.idle_stop(&job, &current).unwrap(), None);
}

async fn attempts_of(f: &Fixture, ids: &[String]) -> Vec<String> {
    let mut seen = Vec::new();
    for id in ids {
        seen.push(f.attempt(id).await);
    }
    seen
}

#[tokio::test]
async fn dcl9_restart_preserves_roles_without_launching_agents() {
    let f = Fixture::new();
    let door = f.spawn(None, None).await.unwrap().base.id;
    let job = spawn_as_agent(&f, &door, json!({"role": "job"}))
        .await
        .unwrap()
        .base
        .id;
    let done = spawn_as_agent(&f, &door, json!({"role": "job"}))
        .await
        .unwrap()
        .base
        .id;
    let consult = spawn_as_agent(&f, &door, json!({"role": "consult"}))
        .await
        .unwrap()
        .base
        .id;
    let ids = [job.clone(), done.clone(), consult.clone()];
    let before = attempts_of(&f, &ids).await;
    let done_attempt = before[1].clone();

    let workstream = f.workstream("w", None).await;
    let f = f.reopen();
    let reported = reports(&[(done.as_str(), vec![done_attempt.as_str()])]);
    let open = f.agents.open_jobs(&reported).unwrap();
    assert_eq!(
        open.iter().map(|j| j.id.as_str()).collect::<Vec<_>>(),
        [job.as_str()],
        "the unreported Job is open; a reported Job and a Consult are not"
    );
    assert_eq!(role_of(&f, &consult).await, json!("consult"));
    assert!(f.agents.is_door(&workstream).await);
    assert!(!f.agents.is_door(&job).await && !f.agents.is_door(&consult).await);
    assert_eq!(
        attempts_of(&f, &ids).await,
        before,
        "no Agent was resumed or started"
    );
    assert!(f.inbox().is_empty());
}

#[tokio::test]
async fn spr1_a_spawn_missing_role_and_order_names_both_in_one_refusal() {
    let f = Fixture::new();
    let door = f.spawn(None, None).await.unwrap().base.id;
    let err = spawn_as_agent(&f, &door, json!({"order": null, "prompt": "detail"}))
        .await
        .unwrap_err();
    assert_eq!(err.code, code::INVALID_PARAMS);
    for named in [
        "`role`",
        "`job`",
        "`consult`",
        "`mode`",
        "`order`",
        "done condition",
        "limits",
    ] {
        assert!(err.message.contains(named), "{named}: {}", err.message);
    }
    assert_eq!(f.tree().await.len(), 1, "a refused spawn leaves no node");
}

#[tokio::test]
async fn spr1_a_spawn_missing_one_field_names_only_it() {
    let f = Fixture::new();
    let door = f.spawn(None, None).await.unwrap().base.id;
    let no_role = spawn_as_agent(&f, &door, json!({"prompt": "detail"}))
        .await
        .unwrap_err();
    assert!(no_role.message.contains("`role`"));
    assert!(!no_role.message.contains("`order`"));
    let no_order = spawn_as_agent(
        &f,
        &door,
        json!({"role": "job", "order": null, "prompt": "detail"}),
    )
    .await
    .unwrap_err();
    assert_eq!(no_order.code, code::INVALID_PARAMS);
    assert!(no_order.message.contains("`order`"));
    assert!(!no_order.message.contains("`role`"));
}

#[tokio::test]
async fn spr1_a_mode_spawn_is_never_asked_for_an_order() {
    let f = Fixture::new();
    let door = f.spawn(None, None).await.unwrap().base.id;
    let err = spawn_as_agent(
        &f,
        &door,
        json!({"role": "mode", "order": null, "prompt": "detail"}),
    )
    .await
    .err();
    if let Some(err) = err {
        assert!(!err.message.contains("`order`"), "{}", err.message);
    }
}

#[tokio::test]
async fn sok1_an_order_without_kind_is_refused_naming_kind_and_its_values() {
    let f = Fixture::new();
    let door = f.spawn(None, None).await.unwrap().base.id;
    let err = spawn_as_agent(
        &f,
        &door,
        json!({"role": "job", "order": {"ask": "x", "limits": []}}),
    )
    .await
    .unwrap_err();
    assert_eq!(err.code, code::INVALID_PARAMS);
    for named in ["order.kind", "work", "clarification"] {
        assert!(err.message.contains(named), "{named}: {}", err.message);
    }
    assert_eq!(f.tree().await.len(), 1, "a refused spawn leaves no node");
}

#[tokio::test]
async fn sok1_an_order_with_kind_is_accepted() {
    let f = Fixture::new();
    let door = f.spawn(None, None).await.unwrap().base.id;
    spawn_as_agent(
        &f,
        &door,
        json!({"role": "job", "order": {"kind": "work", "ask": "x", "limits": []}}),
    )
    .await
    .unwrap();
    assert_eq!(f.tree().await.len(), 2);
}

#[tokio::test]
async fn sok1_a_spawn_missing_role_and_order_kind_names_both_in_one_refusal() {
    let f = Fixture::new();
    let door = f.spawn(None, None).await.unwrap().base.id;
    let err = spawn_as_agent(&f, &door, json!({"order": {"ask": "x", "limits": []}}))
        .await
        .unwrap_err();
    assert_eq!(err.code, code::INVALID_PARAMS);
    for named in ["`role`", "order.kind", "clarification"] {
        assert!(err.message.contains(named), "{named}: {}", err.message);
    }
}

#[tokio::test]
async fn sok2_a_work_order_with_done_when_is_refused_naming_done() {
    let f = Fixture::new();
    let door = f.spawn(None, None).await.unwrap().base.id;
    let err = spawn_as_agent(
        &f,
        &door,
        json!({"role": "job", "order": {"kind": "work", "ask": "x", "doneWhen": "y", "limits": []}}),
    )
    .await
    .unwrap_err();
    assert_eq!(err.code, code::INVALID_PARAMS);
    for named in ["doneWhen", "`done`", "limits"] {
        assert!(err.message.contains(named), "{named}: {}", err.message);
    }
    assert_eq!(f.tree().await.len(), 1, "a refused spawn leaves no node");
}

#[tokio::test]
async fn sok2_a_kindless_order_with_an_unknown_key_is_refused_once_naming_both() {
    let f = Fixture::new();
    let door = f.spawn(None, None).await.unwrap().base.id;
    let err = spawn_as_agent(
        &f,
        &door,
        json!({"role": "job", "order": {"ask": "x", "doneWhen": "y", "limits": []}}),
    )
    .await
    .unwrap_err();
    assert_eq!(err.code, code::INVALID_PARAMS);
    for named in ["order.kind", "clarification", "doneWhen", "`done`"] {
        assert!(err.message.contains(named), "{named}: {}", err.message);
    }
    assert_eq!(f.tree().await.len(), 1);
}

#[tokio::test]
async fn sok2_a_clarification_order_with_an_unknown_key_is_refused() {
    let f = Fixture::new();
    let door = f.spawn(None, None).await.unwrap().base.id;
    let err = spawn_as_agent(
        &f,
        &door,
        json!({"role": "job", "order": {"kind": "clarification", "question": "q", "ask": "x"}}),
    )
    .await
    .unwrap_err();
    assert_eq!(err.code, code::INVALID_PARAMS);
    for named in ["`ask`", "`question`"] {
        assert!(err.message.contains(named), "{named}: {}", err.message);
    }
    assert_eq!(f.tree().await.len(), 1);
}
