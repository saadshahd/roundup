use std::time::Duration;

use contracts::{Kind, Status};
use serde_json::{Value, json};

use crate::common::Fixture;

async fn settle(f: &Fixture, ids: &[&str], settled: bool) -> Result<Value, rpc::RpcError> {
    f.call("rail.setSettled", json!({"ids": ids, "settled": settled}))
        .await
}

async fn base(f: &Fixture, id: &str) -> contracts::agent::NodeBase {
    f.tree()
        .await
        .into_iter()
        .find(|node| node.id == id)
        .unwrap()
        .base
}

fn now_ms() -> i64 {
    std::time::UNIX_EPOCH.elapsed().unwrap().as_millis() as i64
}

fn status(kind: Kind) -> Status {
    Status {
        kind,
        label: "set".into(),
        since: 0,
        finished: "0".into(),
        waiting: None,
    }
}

#[tokio::test]
async fn rpa3_a_new_working_asking_or_failed_status_brings_back_the_row_and_the_rows_above() {
    let f = Fixture::running("sleep 30");
    let root = f.workstream("alpha", None).await;
    let child = f.spawn(Some(&root), None).await.unwrap().base.id;
    for kind in [Kind::Working, Kind::NeedsYou, Kind::Error] {
        f.agents.set_status_for_test(&child, status(Kind::Idle));
        settle(&f, &[&root], true).await.unwrap();
        settle(&f, &[&child], true).await.unwrap();
        f.agents.set_status_for_test(&child, status(Kind::Idle));
        assert!(base(&f, &child).await.settled, "{kind:?}");
        f.agents.set_status_for_test(&child, status(kind));
        assert!(!base(&f, &child).await.settled, "{kind:?}");
        assert!(!base(&f, &root).await.settled, "{kind:?}");
    }
}

#[tokio::test]
async fn rpa3_the_state_it_had_when_settled_and_a_restart_bring_nothing_back() {
    let f = Fixture::running("sleep 30");
    let id = f.spawn(None, None).await.unwrap().base.id;
    f.agents.set_status_for_test(&id, status(Kind::NeedsYou));
    settle(&f, &[&id], true).await.unwrap();
    f.agents.set_status_for_test(&id, status(Kind::NeedsYou));
    assert!(base(&f, &id).await.settled);
    let f = f.reopen();
    f.agents.reattach_owners().await;
    assert!(base(&f, &id).await.settled);
}

#[tokio::test]
async fn rpa4_setsettled_refuses_a_working_row_and_moves_no_other_id() {
    let f = Fixture::running("sleep 30");
    let root = f.workstream("alpha", None).await;
    let child = f.spawn(Some(&root), None).await.unwrap().base.id;
    let other = f.spawn(None, None).await.unwrap().base.id;
    f.agents.set_status_for_test(&other, status(Kind::Idle));
    f.agents.set_status_for_test(&child, status(Kind::Working));
    for refused in [root.as_str(), child.as_str(), "ext:echo"] {
        let err = settle(&f, &[&other, refused], true).await.unwrap_err();
        assert_eq!(err.code, rpc::code::INVALID_PARAMS);
        assert!(err.message.contains(refused), "{err}");
        assert!(!base(&f, &other).await.settled);
    }
}

#[tokio::test]
async fn rpa6_a_snooze_ends_at_its_time_and_one_already_past_ends_at_the_next_start() {
    let f = Fixture::running("sleep 30");
    let id = f.spawn(None, None).await.unwrap().base.id;
    let now = now_ms();
    let past = f
        .call(
            "rail.setLater",
            json!({"ids": [&id], "later": true, "until": now}),
        )
        .await
        .unwrap_err();
    assert_eq!(past.code, rpc::code::INVALID_PARAMS);
    let ends = async |f: &Fixture| {
        let ended = async {
            while base(f, &id).await.later {
                tokio::task::yield_now().await;
            }
        };
        tokio::time::timeout(Duration::from_secs(5), async {
            tokio::select! {
                () = f.agents.end_snoozes() => {}
                () = ended => {}
            }
        })
        .await
        .unwrap();
    };
    let snooze = async |f: &Fixture| {
        let until = now_ms() + 200;
        f.call(
            "rail.setLater",
            json!({"ids": [&id], "later": true, "until": until}),
        )
        .await
        .unwrap();
        assert_eq!(base(f, &id).await.later_until, Some(until));
        until
    };
    let until = snooze(&f).await;
    ends(&f).await;
    let back = base(&f, &id).await;
    assert!(back.returned_at >= Some(until) && back.later_until.is_none());
    let until = snooze(&f).await;
    while now_ms() <= until {
        tokio::task::yield_now().await;
    }
    let f = f.reopen();
    assert!(base(&f, &id).await.later);
    ends(&f).await;
}

#[tokio::test]
async fn rpa6_a_snooze_whose_save_fails_waits_before_the_next_try() {
    let f = Fixture::running("sleep 30");
    let id = f.spawn(None, None).await.unwrap().base.id;
    let until = now_ms() + 200;
    f.call(
        "rail.setLater",
        json!({"ids": [&id], "later": true, "until": until}),
    )
    .await
    .unwrap();
    let db = rusqlite::Connection::open(f.dir.path().join("agents.db")).unwrap();
    db.execute_batch(
        "CREATE TABLE tries (at INTEGER);
         CREATE TRIGGER refuse_end BEFORE UPDATE OF returned_at ON nodes
         BEGIN INSERT INTO tries VALUES (1); SELECT RAISE(FAIL, 'save refused'); END;",
    )
    .unwrap();
    while now_ms() <= until {
        tokio::task::yield_now().await;
    }
    tokio::time::timeout(Duration::from_secs(1), f.agents.end_snoozes())
        .await
        .unwrap_err();
    let tries: i64 = db
        .query_row("SELECT COUNT(*) FROM tries", [], |row| row.get(0))
        .unwrap();
    assert!(
        (1..=2).contains(&tries),
        "one try, and one more for the wake `rail.setLater` left: {tries}"
    );
    assert!(base(&f, &id).await.later);
}
