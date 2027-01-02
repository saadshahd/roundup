use std::sync::{Arc, Mutex, OnceLock, Weak};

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
        .start_pickup(
            &f.ctx(),
            &a,
            "note-a",
            Some("Next step: x"),
            false,
            None,
            None,
        )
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

#[tokio::test]
async fn ax11230b_the_todos_move_before_the_continuation_has_a_terminal() {
    let seen: Arc<Mutex<Vec<bool>>> = Arc::default();
    let cell: Arc<OnceLock<Weak<Fixture>>> = Arc::default();
    let wiring = {
        let (seen, cell) = (Arc::clone(&seen), Arc::clone(&cell));
        agents::Quiet::default().with_todos(move |_, to| {
            let f = cell.get().and_then(Weak::upgrade).unwrap();
            let node = f.agents.tree().unwrap().into_iter().find(|n| n.id == to);
            seen.lock()
                .unwrap()
                .push(node.is_some_and(|n| n.terminal_id().is_none()));
        })
    };
    let f = Arc::new(Fixture::running_wired(":", wiring));
    cell.set(Arc::downgrade(&f)).unwrap();
    let a = f.spawn(None, None).await.unwrap().base.id;
    f.until(|tree| status_of(tree, &a).kind == Kind::Done).await;
    f.agents
        .start_pickup(
            &f.ctx(),
            &a,
            "note-a",
            Some("Next step: x"),
            false,
            None,
            None,
        )
        .await
        .unwrap();
    assert_eq!(*seen.lock().unwrap(), [true]);
}

#[tokio::test]
async fn pu17_a_pickup_that_cannot_clear_the_old_agent_has_started_the_new_one() {
    let (f, a) = ended(&Arc::default()).await;
    let db = rusqlite::Connection::open(f.dir.path().join("agents.db")).unwrap();
    db.execute_batch(
        "CREATE TRIGGER full BEFORE DELETE ON nodes
         BEGIN SELECT RAISE(ABORT, 'database or disk is full'); END",
    )
    .unwrap();

    let note = Some("Next step: x");
    let b = f
        .agents
        .start_pickup(&f.ctx(), &a, "note-a", note, false, None, None)
        .await
        .unwrap();
    let on_rail: Vec<_> = f
        .agents
        .tree()
        .unwrap()
        .into_iter()
        .map(|n| n.id.clone())
        .collect();
    assert!(on_rail.contains(&a) && on_rail.contains(&b.id));
}
