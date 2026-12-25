use crate::inbox::tests::{live, pending, setup};

use super::*;
use std::collections::HashMap;

#[tokio::test(start_paused = true)]
async fn rc8901d_a_rename_event_records_the_name_and_a_read_writes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let (messages, rail, _) = setup(dir.path());
    let mut sender = live("a");
    sender.name = "first".into();
    lock(&rail.nodes).push(sender);
    let changes = || lock(&messages.inner.store).db.total_changes();
    let before = changes();
    load_rail_nodes(&messages.inner).await.unwrap();
    assert_eq!(changes(), before);
    assert_eq!(
        lock(&messages.inner.store).sender_name("a").unwrap(),
        "an Agent that is gone"
    );
    observe_rail_nodes(&messages.inner).await.unwrap();
    assert_eq!(
        lock(&messages.inner.store).sender_name("a").unwrap(),
        "first"
    );
    lock(&messages.inner.store)
        .record_sender_name("a", "renamed")
        .unwrap();
    let _ = pending(&messages, &Actor::user(), "after");
    assert_eq!(
        lock(&messages.inner.store).sender_name("a").unwrap(),
        "renamed"
    );
}

fn digest(weight: u32) -> crate::pushes::Payload {
    crate::pushes::Payload::Digest {
        entries: Vec::new(),
        stands_for: weight,
        as_of: Vec::new(),
    }
}

#[tokio::test(start_paused = true)]
async fn rc8901c_rail_tree_counts_without_reading_messages() {
    let dir = tempfile::tempdir().unwrap();
    let (messages, _rail, _) = setup(dir.path());
    let _ = pending(&messages, &Actor::user(), "a");
    let _ = crate::inbox::tests::pending_as(&messages, &Actor::user(), "d", &digest(3));
    let kept = messages.waiting_counts().await.unwrap();
    assert_eq!(kept.get("m"), Some(&4));
    lock(&messages.inner.store)
        .db
        .execute_batch("DROP TABLE messages")
        .unwrap();
    assert_eq!(messages.waiting_counts().await.unwrap(), kept);
    assert_eq!(messages.waiting_counts_unquiet().await.unwrap().len(), 1);
}

#[tokio::test(start_paused = true)]
async fn rc8901c_counts_equal_a_fresh_count_after_any_sequence() {
    let dir = tempfile::tempdir().unwrap();
    let (messages, _rail, _) = setup(dir.path());
    let daemon = Actor::daemon();
    let mut ids = Vec::new();
    let fresh = |with_quiet: bool| {
        let store = lock(&messages.inner.store);
        let pending = store.pending_all().unwrap();
        let payloads = store.payloads(&pending).unwrap();
        let mut counts: HashMap<String, u32> = HashMap::new();
        for message in &pending {
            let payload = payloads.of(message);
            let quiet = (payload.is_digest() || crate::pushes::is_passive(message))
                && !store.in_flight(message.id).unwrap();
            if with_quiet || !quiet {
                *counts.entry(message.to.clone()).or_default() += payload.weight();
            }
        }
        counts
    };
    let check = |step: &str| {
        let (quiet, unquiet) = (fresh(true), fresh(false));
        let store = lock(&messages.inner.store);
        assert_eq!(store.door_waiting(true).unwrap(), quiet, "{step}");
        assert_eq!(store.door_waiting(false).unwrap(), unquiet, "{step}");
    };
    ids.push(pending(&messages, &Actor::user(), "note").id);
    ids.push(crate::inbox::tests::pending_as(&messages, &Actor::user(), "d", &digest(3)).id);
    ids.push(
        crate::inbox::tests::pending_as(&messages, &daemon, "[settled] x", &Default::default()).id,
    );
    ids.push(crate::inbox::tests::pending_as(&messages, &daemon, "other", &Default::default()).id);
    check("sent");
    for id in &ids {
        lock(&messages.inner.store).record_flight(*id, 1).unwrap();
        check("in flight");
    }
    lock(&messages.inner.store)
        .record_flight(ids[1], 2)
        .unwrap();
    check("typed again");
    lock(&messages.inner.store).clear_flight(ids[2]).unwrap();
    check("flight cleared");
    let set = |sql: &str, id: u32| {
        lock(&messages.inner.store)
            .db
            .execute(sql, rusqlite::params![id])
            .unwrap();
    };
    set(
        "UPDATE messages SET status = 'delivered' WHERE id = ?1",
        ids[0],
    );
    check("delivered");
    set(
        "UPDATE messages SET status = 'dropped' WHERE id = ?1",
        ids[2],
    );
    check("dropped");
    lock(&messages.inner.store).clear_flights_to("m").unwrap();
    check("flights cleared");
    set("DELETE FROM messages WHERE id = ?1", ids[1]);
    check("deleted");
    set(
        "UPDATE messages SET status = 'pending' WHERE id = ?1",
        ids[0],
    );
    check("pending again");
}

async fn cost_of_a_rail_change(messages: &Messages) -> (usize, u64) {
    let changes = || lock(&messages.inner.store).db.total_changes();
    let before = changes();
    let statements = statements_run(messages, async {
        assert!(crate::resync(&messages.inner).await);
    })
    .await;
    (statements, changes() - before)
}

async fn rail_with_removed(
    dir: &Path,
    removed: usize,
) -> (Messages, Arc<crate::inbox::tests::BatchRail>) {
    let (messages, rail, _) = setup(dir);
    lock(&rail.nodes).extend((1..32).map(|i| live(&format!("live-{i}"))));
    let kept = lock(&rail.nodes).clone();
    lock(&rail.nodes).extend((0..removed).map(|i| live(&format!("removed-{i}"))));
    let _ = pending(&messages, &Actor::user(), "waiting");
    assert!(crate::resync(&messages.inner).await);
    *lock(&rail.nodes) = kept;
    assert!(crate::resync(&messages.inner).await);
    (messages, rail)
}

#[tokio::test(start_paused = true)]
async fn rc8901l_a_rail_change_costs_what_it_moved() {
    let mut costs = Vec::new();
    for removed in [8, 800] {
        let dir = tempfile::tempdir().unwrap();
        let (messages, rail) = rail_with_removed(dir.path(), removed).await;
        let unmoved = cost_of_a_rail_change(&messages).await;
        lock(&rail.nodes)[1].door_mut().unwrap().status_revision =
            contracts::agent::Ordinal::parse("7");
        let moved = cost_of_a_rail_change(&messages).await;
        lock(&rail.nodes).pop();
        let gone = cost_of_a_rail_change(&messages).await;
        costs.push((unmoved, moved, gone));
    }
    assert_eq!(costs[0], costs[1], "a Rail change pays for removed Agents");
    let (unmoved, moved, _) = costs[0];
    assert_eq!(unmoved, (2, 0), "nothing moved, so two reads and no write");
    assert!(moved.0 <= 20, "one Agent moved: {moved:?}");
}

#[tokio::test(start_paused = true)]
async fn rc8901l_a_removal_ends_a_restart_kept_after_an_earlier_removal() {
    let dir = tempfile::tempdir().unwrap();
    let (messages, _) = rail_with_removed(dir.path(), 1).await;
    lock(&messages.inner.store)
        .reserve_restart("removed-0", "k", 1, None)
        .unwrap();
    assert!(crate::resync(&messages.inner).await);
    assert!(
        !lock(&messages.inner.store)
            .is_reserved("removed-0")
            .unwrap()
    );
}

#[tokio::test(start_paused = true)]
async fn rc8901l_a_receiver_left_alone_is_one_a_full_pass_would_not_change() {
    use crate::delivery::reconcile_node_into;
    use crate::store::ReceiverState;
    use crate::tests::{at, edit, workstream};
    let dir = tempfile::tempdir().unwrap();
    let (messages, _, _) = setup(dir.path());
    let mut store = lock(&messages.inner.store);
    let mut rows = Vec::new();
    for door in [false, true] {
        for kind in [Kind::Working, Kind::Done, Kind::Error] {
            for terminal in [false, true] {
                let base = edit(live("x"), |facts| {
                    facts.status.as_mut().unwrap().kind = kind;
                    facts.terminal_id = facts.terminal_id.take().filter(|_| terminal);
                });
                let node = at(if door { workstream(base) } else { base }, "2", "5");
                for attempt in [1, 2, 3] {
                    for (revision, closed_revision, closed) in [
                        (5, -1, false),
                        (5, 5, false),
                        (5, 5, true),
                        (4, -1, false),
                        (i64::MAX, i64::MAX, true),
                    ] {
                        for protection in ["", "reserved", "retiring"] {
                            for bound in [None, Some((1, 5)), Some((2, 0)), Some((2, 5))] {
                                for in_flight in [false, true] {
                                    let state = ReceiverState {
                                        attempt,
                                        revision,
                                        closed_revision,
                                        closed,
                                    };
                                    rows.push((node.clone(), state, protection, bound, in_flight));
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    let dump = |store: &Store, id: &str| {
        let pending: Vec<_> = store
            .list_pending_to(id)
            .unwrap()
            .into_iter()
            .map(|m| {
                (
                    m.id,
                    store.bound(m.id).unwrap(),
                    store.in_flight(m.id).unwrap(),
                )
            })
            .collect();
        (store.generation(id).unwrap(), pending)
    };
    let mut left_alone = 0;
    let total = rows.len();
    store
        .atomically(|store| {
            for (n, (mut node, state, protection, bound, in_flight)) in rows.into_iter().enumerate()
            {
                let id = format!("r{n}");
                node.base.id.clone_from(&id);
                store.set_generation(&id, state)?;
                match protection {
                    "reserved" => store.reserve_restart(&id, "k", 1, None)?,
                    "retiring" => store.reserve_retirement(&id, "k")?,
                    _ => {}
                }
                if let Some(bound) = bound {
                    let message = store.insert(
                        &Actor::user(),
                        &id,
                        MessageKind::Note,
                        "x",
                        None,
                        MessageStatus::Pending,
                        None,
                        0,
                        bound,
                        &crate::pushes::Payload::Note,
                    )?;
                    if in_flight {
                        store.record_flight(message.id, message.id)?;
                    }
                }
                let seen = store.seen_receivers(&[&id])?.remove(&id).unwrap();
                if !crate::resync::settled(&node, &seen) {
                    continue;
                }
                left_alone += 1;
                let before = dump(store, &id);
                let mut events = Vec::new();
                reconcile_node_into(store, &node, true, &mut events)?;
                let case = format!("{node:?} {state:?} {protection} {bound:?} {in_flight}");
                assert_eq!(dump(store, &id), before, "{case}");
                assert!(events.is_empty(), "{case}");
            }
            Ok(())
        })
        .unwrap();
    assert!(
        left_alone > total / 20,
        "{left_alone} of {total} left alone"
    );
}
