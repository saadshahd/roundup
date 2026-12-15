use std::sync::Arc;

use serde_json::json;

use crate::common::Fixture;
use crate::ise8838::idle_job;
use crate::resume::CONVERSATION;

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
        (n.name.clone(), n.parent.clone(), n.can_resume())
    };
    let before = row(f.tree().await);
    assert!(before.2);
    assert_eq!(row(f.tree().await), before);
    let f = f.reopen();
    assert_eq!(row(f.tree().await), before);
}

#[tokio::test]
async fn srr10252b_a_failed_resume_names_its_cause_and_keeps_the_row() {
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
    tokio::task::spawn_blocking(|| std::thread::sleep(std::time::Duration::from_millis(300)))
        .await
        .unwrap();
    tokio::time::advance(std::time::Duration::from_secs(11)).await;
    tokio::time::resume();

    let err = call.await.unwrap().unwrap_err();

    assert_eq!(err.code, rpc::code::CONFLICT, "{err}");
    let missing = f
        .call("agent.prompt", json!({"id": "99999", "text": "x"}))
        .await;
    assert_eq!(missing.unwrap_err().code, rpc::code::NOT_FOUND);
    let tree = f.tree().await;
    assert!(tree.iter().find(|n| n.id == id).unwrap().can_resume());
}

#[tokio::test]
async fn srr10252b_a_prompt_to_a_stopped_reviewer_by_name_resumes_it() {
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
    std::fs::remove_file(f.dir.path().join("typed")).ok();

    let f = Arc::new(f);
    let call = {
        let (f, id, ctx) = (Arc::clone(&f), id.clone(), ctx);
        tokio::spawn(async move {
            rpc::Module::call(
                &f.agents,
                &ctx,
                "agent.prompt",
                json!({"id": id, "text": "head moved"}),
            )
            .await
        })
    };
    f.until_attempt_changed(&id, &old).await;
    f.session_start(&id, CONVERSATION, "resume").await.unwrap();
    let text = crate::steer::paste("head moved");
    let typed = crate::steer::until_typed(&f, text.len()).await;
    assert_eq!(typed.matches("head moved").count(), 1, "{typed:?}");
    crate::steer::signal(&f, &id, "UserPromptSubmit").await;
    call.await.unwrap().unwrap();

    let argv = std::fs::read_to_string(f.dir.path().join("argv.txt")).unwrap();
    assert!(
        argv.lines()
            .any(|l| l.contains(&format!("--resume {CONVERSATION}"))),
        "{argv}"
    );
}
