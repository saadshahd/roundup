use std::sync::Arc;

use contracts::agent::RailNode;
use rpc::code;
use serde_json::json;

use crate::common::Fixture;
use crate::resume::CONVERSATION;
use crate::steer::signal;

const SCRIPT: &str = "case \"$*\" in *--resume*) until [ -e \"$(dirname \"$0\")/quit-again\" ]; do sleep 0.02; done;; *) until [ -e \"$(dirname \"$0\")/quit\" ]; do sleep 0.02; done;; esac";

async fn started(f: &Fixture) -> RailNode {
    let cwd = f.dir.path().to_string_lossy().into_owned();
    let node = f
        .call("agent.spawn", json!({"cwd": cwd, "engine": "claude-code"}))
        .await
        .unwrap();
    let node: RailNode = serde_json::from_value(node).unwrap();
    f.session_start(&node.id, CONVERSATION, "startup")
        .await
        .unwrap();
    f.tree()
        .await
        .into_iter()
        .find(|n| n.id == node.id)
        .unwrap()
}

async fn exit_program(f: &Fixture, node: &RailNode, quit: &str) {
    std::fs::write(f.dir.path().join(quit), "1").unwrap();
    crate::common::until_holds("the program exits", || {
        std::fs::read_dir(f.dir.path()).is_ok()
    })
    .await;
    while f.terminals.list().await.iter().any(|t| t.running) {
        tokio::task::yield_now().await;
    }
    f.until(|tree| tree.iter().any(|n| n.id == node.id)).await;
}

#[tokio::test]
async fn rd11831_an_exited_program_reads_as_ended_and_a_plain_resume_starts_it() {
    let f = Arc::new(Fixture::running(SCRIPT));
    let node = started(&f).await;
    signal(&f, &node.id, "SessionEnd").await;
    exit_program(&f, &node, "quit").await;
    let before = f.attempt(&node.id).await;

    let pending = {
        let (f, id) = (Arc::clone(&f), node.id.clone());
        tokio::spawn(async move { f.resume(&id).await })
    };
    f.until_attempt_changed(&node.id, &before).await;
    f.session_start(&node.id, CONVERSATION, "resume")
        .await
        .unwrap();

    assert_eq!(pending.await.unwrap().unwrap().id, node.id);
}

#[tokio::test]
async fn rd11831_an_exit_after_a_killed_stop_marks_the_current_attempt_ended() {
    let f = Arc::new(Fixture::running(SCRIPT));
    let node = started(&f).await;
    f.call("agent.stop", json!({"id": node.id})).await.unwrap();
    let before = f.attempt(&node.id).await;

    let pending = {
        let (f, id) = (Arc::clone(&f), node.id.clone());
        tokio::spawn(async move { f.resume(&id).await })
    };
    f.until_attempt_changed(&node.id, &before).await;
    f.session_start(&node.id, CONVERSATION, "resume")
        .await
        .unwrap();
    pending.await.unwrap().unwrap();
    let current = started_again(&f, &node.id).await;
    exit_program(&f, &current, "quit-again").await;

    std::fs::remove_file(f.dir.path().join("quit-again")).unwrap();
    let before = f.attempt(&node.id).await;
    let pending = {
        let (f, id) = (Arc::clone(&f), node.id.clone());
        tokio::spawn(async move { f.resume(&id).await })
    };
    f.until_attempt_changed(&node.id, &before).await;
    f.session_start(&node.id, CONVERSATION, "resume")
        .await
        .unwrap();
    assert_eq!(pending.await.unwrap().unwrap().id, node.id);
}

#[tokio::test]
async fn rd11831b_a_resumed_agent_at_rest_takes_a_message_before_any_prompt() {
    let script = format!(
        "case \"$*\" in *--resume*) {} ;; *) until [ -e \"$(dirname \"$0\")/quit\" ]; do sleep 0.02; done;; esac",
        crate::common::GATED
    );
    let f = Arc::new(Fixture::running(&script));
    let node = started(&f).await;
    signal(&f, &node.id, "SessionEnd").await;
    exit_program(&f, &node, "quit").await;
    let before = f.attempt(&node.id).await;
    let pending = {
        let (f, id) = (Arc::clone(&f), node.id.clone());
        tokio::spawn(async move { f.resume(&id).await })
    };
    f.until_attempt_changed(&node.id, &before).await;
    f.session_start(&node.id, CONVERSATION, "resume")
        .await
        .unwrap();
    pending.await.unwrap().unwrap();
    crate::common::star(f.dir.path());
    crate::steer::start(&f, &node.id).await;

    let taken = {
        let (f, id) = (Arc::clone(&f), node.id.clone());
        tokio::spawn(async move { f.agents.prompt(&id, agents::Steer::Message("hi")).await })
    };
    assert!(crate::steer::until_typed(&f, 2).await.contains("hi"));
    signal(&f, &node.id, "UserPromptSubmit").await;
    assert_eq!(taken.await.unwrap(), Ok(()));
}

async fn started_again(f: &Fixture, id: &str) -> RailNode {
    f.tree().await.into_iter().find(|n| n.id == id).unwrap()
}

#[tokio::test]
async fn rd11831_a_live_program_still_refuses_a_plain_resume() {
    let f = Fixture::running(SCRIPT);
    let node = started(&f).await;

    let err = f.resume(&node.id).await.unwrap_err();

    assert_eq!(err.code, code::CONFLICT);
    assert!(err.message.contains("program is still running"), "{err}");
}
