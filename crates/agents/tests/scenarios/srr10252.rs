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
async fn srr10252a_a_stopped_reviewer_row_survives_a_reread() {
    let f = Fixture::running(FAKE);
    let (id, _) = idle_job(&f, "job").await;
    let before = f.tree().await.len();
    f.call("agent.stop", json!({"id": id})).await.unwrap();
    let tree = f.tree().await;
    assert_eq!(tree.len(), before);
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
