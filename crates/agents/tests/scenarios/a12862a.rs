use std::sync::Arc;

use contracts::Kind;
use rpc::code;

use crate::common::{Fixture, hold_starts, release, status_of};
use crate::resume::{CONVERSATION, exited_with_conversation};

async fn launching(
    f: &Arc<Fixture>,
) -> (
    tokio::task::JoinHandle<Result<contracts::agent::RailNode, rpc::RpcError>>,
    String,
) {
    let spawning = {
        let f = Arc::clone(f);
        tokio::spawn(async move { f.spawn(None, None).await })
    };
    let tree = f.until(|t| !t.is_empty()).await;
    (spawning, tree[0].id.clone())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a12862a_a_stop_during_launch_is_accepted_and_leaves_no_terminal() {
    let f = Arc::new(Fixture::running("sleep 30"));
    let config = hold_starts(&f);
    let (spawning, id) = launching(&f).await;

    f.stop(&id).await.unwrap();

    release(config).await;
    let _ = spawning.await.unwrap();
    let tree = f.until(|t| status_of(t, &id).kind == Kind::Done).await;
    assert_eq!(status_of(&tree, &id).kind, Kind::Done);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a12862a_a_launch_that_succeeds_after_the_stop_is_closed() {
    let f = Arc::new(Fixture::running("sleep 30"));
    let config = hold_starts(&f);
    let (spawning, id) = launching(&f).await;
    f.stop(&id).await.unwrap();

    release(config).await;

    spawning.await.unwrap().unwrap();
    f.until(|t| status_of(t, &id).kind == Kind::Done).await;
    f.stop(&id).await.unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a12862a_a_launch_that_fails_after_the_stop_is_not_retried() {
    let f = Arc::new(Fixture::running("exit 3"));
    let config = hold_starts(&f);
    let (spawning, id) = launching(&f).await;
    f.stop(&id).await.unwrap();

    release(config).await;

    let _ = spawning.await.unwrap();
    let tree = f.tree().await;
    assert_ne!(
        tree.iter()
            .find(|n| n.id == id)
            .and_then(|n| n.status().map(|s| s.kind)),
        Some(Kind::Working)
    );
}

#[tokio::test]
async fn a12862a_a_stop_during_a_resume_is_still_refused() {
    let f = Fixture::running("sleep 30");
    let node = exited_with_conversation(&f, CONVERSATION).await;
    let f = Arc::new(f);
    let old_attempt = node.attempt().unwrap();
    let resuming = {
        let (f, id) = (Arc::clone(&f), node.id.clone());
        tokio::spawn(async move { f.resume(&id).await })
    };
    f.until_attempt_changed(&node.id, &old_attempt).await;

    let stopped = f.stop(&node.id).await;

    assert_eq!(stopped.unwrap_err().code, code::CONFLICT);
    f.session_start(&node.id, CONVERSATION, "resume")
        .await
        .unwrap();
    resuming.await.unwrap().unwrap();
}
