use crate::common::Fixture;
use contracts::agent::RailNode;
use rpc::Module;
use serde_json::json;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

const ORDER: &str = "Write the opening hours.";

async fn order(f: &Fixture, caller: &str, ask: &str) -> String {
    let mut ctx = f.ctx();
    ctx.actor = contracts::Actor {
        kind: contracts::ActorKind::Agent,
        id: caller.to_owned(),
        parent: None,
    };
    let params = json!({
        "name": "Ben", "cwd": f.dir.path(), "role": "job",
        "order": {"kind": "work", "ask": ask, "limits": []},
    });
    let node = f.agents.call(&ctx, "agent.spawn", params).await.unwrap();
    serde_json::from_value::<RailNode>(node).unwrap().base.id
}

async fn children(f: &Fixture, caller: &str) -> Vec<String> {
    f.tree()
        .await
        .into_iter()
        .filter(|node| node.parent.as_deref() == Some(caller))
        .map(|node| node.base.id)
        .collect()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn swb11068c_a_slow_disk_leaves_a_row_and_the_same_order_returns_it() {
    let slow = Arc::new(AtomicBool::new(false));
    let (entered, entry) = mpsc::channel();
    let (thaw, thawed) = mpsc::channel::<()>();
    let (hold, thawed) = (Arc::clone(&slow), Mutex::new(thawed));
    let wiring = agents::Quiet::default().with_noting(move || {
        if hold.swap(false, Ordering::SeqCst) {
            entered.send(()).unwrap();
            thawed.lock().unwrap().recv().unwrap();
        }
    });
    let f = Arc::new(Fixture::running_wired("sleep 30", wiring));
    let caller = f.spawn(None, None).await.unwrap().base.id;
    slow.store(true, Ordering::SeqCst);

    let first = tokio::spawn({
        let (f, caller) = (Arc::clone(&f), caller.clone());
        async move { order(&f, &caller, ORDER).await }
    });
    tokio::task::block_in_place(|| entry.recv_timeout(Duration::from_secs(10)).unwrap());
    let shown = children(&f, &caller).await;
    let again = order(&f, &caller, ORDER).await;
    thaw.send(()).unwrap();

    let first = first.await.unwrap();
    assert_eq!(again, first);
    assert_eq!(shown, [first]);
}

#[tokio::test]
async fn swb11068c_an_order_given_again_after_a_late_answer_returns_the_first_child() {
    let f = Fixture::running("sleep 30");
    let caller = f.spawn(None, None).await.unwrap().base.id;
    let late = async {
        while children(&f, &caller).await.is_empty() {
            tokio::task::yield_now().await;
        }
        tokio::time::pause();
        tokio::time::advance(rpc::CALL_TIMEOUT).await;
        tokio::time::resume();
    };
    let (first, ()) = tokio::join!(order(&f, &caller, ORDER), late);
    let attempt = f.attempt(&first).await;
    f.call(
        "agent.signal",
        json!({"id": first, "attempt": attempt, "payload": {
            "hook_event_name": "SessionStart", "session_id": "s1", "source": "startup"}}),
    )
    .await
    .unwrap();

    let other = order(&f, &caller, "Test the search box.").await;
    let again = order(&f, &caller, ORDER).await;
    let anew = order(&f, &caller, ORDER).await;

    assert_ne!(other, first);
    assert_eq!(again, first);
    assert_ne!(anew, first, "its answer was heard, so this is a new order");
}

#[tokio::test]
async fn swb11068c_a_store_busy_past_its_own_wait_does_not_end_a_running_child() {
    let f = Fixture::running("echo >> started; sleep 30");
    let caller = f.spawn(None, None).await.unwrap().base.id;
    let db = rusqlite::Connection::open(f.dir.path().join("agents.db")).unwrap();
    let prepared = || {
        db.query_row("SELECT count(*) FROM instruction_deliveries", [], |row| {
            row.get::<_, i64>(0)
        })
        .unwrap()
    };
    let before = prepared();
    let mut look = tokio::time::interval(Duration::from_millis(1));
    let hold = async {
        while prepared() == before {
            look.tick().await;
        }
        db.execute_batch("BEGIN IMMEDIATE").unwrap();
        while started(f.dir.path()) < 2 {
            look.tick().await;
        }
        tokio::time::sleep(Duration::from_secs(6)).await;
        db.execute_batch("COMMIT").unwrap();
    };

    let (first, ()) = tokio::join!(order(&f, &caller, ORDER), hold);

    assert_eq!(children(&f, &caller).await, [first]);
    assert_eq!(started(f.dir.path()), 2);
}

fn started(folder: &Path) -> usize {
    std::fs::read_to_string(folder.join("started")).map_or(0, |log| log.lines().count())
}
