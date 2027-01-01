use std::sync::Arc;

use serde_json::json;

use crate::common::Fixture;
use crate::ise8838::idle_job;

const FAKE: &str = "echo \"$PWD $@\" >> argv.txt; echo $$ > pid; stty raw -echo; \
    printf '\\033]0;\\342\\234\\263 Claude Code\\007'; exec cat >> typed";

async fn coordinator_ctx(f: &Fixture, job: &str) -> rpc::Ctx {
    let tree = f.tree().await;
    let door = tree.iter().find(|n| n.id != job).unwrap().id.clone();
    let mut ctx = f.ctx();
    ctx.actor = contracts::Actor {
        kind: contracts::ActorKind::Agent,
        id: door,
        parent: None,
    };
    ctx
}

#[tokio::test]
async fn srr10252a_a_stopped_reviewer_row_survives_a_reread_and_a_reopen() {
    let f = Fixture::running(FAKE);
    let (id, _) = idle_job(&f, "job").await;
    f.call("agent.stop", json!({"id": id})).await.unwrap();
    let row = |tree: Vec<contracts::agent::RailNode>| {
        let n = tree.into_iter().find(|n| n.id == id).unwrap();
        (
            n.name.clone(),
            n.parent.clone(),
            n.work(),
            n.worktree(),
            n.has_conversation(),
            n.can_resume(),
        )
    };
    let before = row(f.tree().await);
    assert!(before.4 && before.5);
    assert_eq!(row(f.tree().await), before);
    let f = f.reopen();
    assert_eq!(row(f.tree().await), before);
}

async fn failed_resume() -> (Fixture, String, rpc::RpcError) {
    let f = Fixture::running(FAKE);
    let (id, _) = idle_job(&f, "job").await;
    f.call("agent.stop", json!({"id": id})).await.unwrap();
    let ctx = coordinator_ctx(&f, &id).await;
    let old = f
        .tree()
        .await
        .iter()
        .find(|n| n.id == id)
        .unwrap()
        .attempt()
        .unwrap();
    tokio::time::pause();
    let f = Arc::new(f);
    let call = {
        let (f, id) = (Arc::clone(&f), id.clone());
        tokio::spawn(async move {
            rpc::Module::call(
                &f.agents,
                &ctx,
                "agent.prompt",
                json!({"id": id, "text": "x"}),
            )
            .await
        })
    };
    f.until_attempt_changed(&id, &old).await;
    assert!(f.tree().await.iter().any(|n| n.id == id));
    agents::lane::unlaned()
        .joined(|| std::thread::sleep(std::time::Duration::from_millis(300)))
        .await
        .unwrap();
    tokio::time::advance(std::time::Duration::from_secs(11)).await;
    tokio::time::resume();

    let err = call.await.unwrap().unwrap_err();
    let f = Arc::into_inner(f).unwrap();
    (f, id, err)
}

#[tokio::test]
async fn srr10252a_b_a_failed_resume_names_its_cause_and_keeps_the_row() {
    let (f, id, err) = failed_resume().await;
    assert_eq!(
        err.code,
        rpc::code::CONFLICT,
        "the failure names its cause: {err}"
    );
    let missing = f
        .call("agent.prompt", json!({"id": "99999", "text": "x"}))
        .await;
    assert_eq!(
        missing.unwrap_err().code,
        rpc::code::NOT_FOUND,
        "only a missing row is not found"
    );
    let tree = f.tree().await;
    let node = tree
        .iter()
        .find(|n| n.id == id)
        .expect("the row seen during the resume is still there after it fails");
    assert!(node.can_resume(), "the row can still resume");
    assert!(node.has_conversation(), "the row keeps its conversation");
}
