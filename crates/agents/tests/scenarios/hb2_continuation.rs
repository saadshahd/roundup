use std::sync::{Arc, Mutex};

use crate::common::{Fixture, status_of};
use contracts::Kind;

async fn ended(handed: &Arc<Mutex<Vec<(String, String)>>>) -> (Fixture, String) {
    let log = Arc::clone(handed);
    let wiring =
        agents::Quiet::default().with_todos(move |from, to| log.lock().unwrap().push((from, to)));
    let f = Fixture::running_wired(":", wiring);
    let a = f.spawn(None, None).await.unwrap().base.id;
    f.until(|tree| status_of(tree, &a).kind == Kind::Done).await;
    (f, a)
}

#[tokio::test]
async fn hb2_a_continuation_inherits_the_ended_agents_open_todos() {
    let handed = Arc::default();
    let (f, a) = ended(&handed).await;
    let b = f
        .agents
        .start_pickup(&f.ctx(), &a, "note-a", "Next step: x", false, None)
        .await
        .unwrap();
    assert_eq!(*handed.lock().unwrap(), [(a, b.base.id)]);
}

#[tokio::test]
async fn hb2_without_a_continuation_the_ended_message_is_unchanged() {
    let handed = Arc::default();
    let (f, a) = ended(&handed).await;
    f.call("agent.stop", serde_json::json!({"id": a}))
        .await
        .unwrap();
    assert!(handed.lock().unwrap().is_empty());
}
