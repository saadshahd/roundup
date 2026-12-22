use std::cell::Cell;

use contracts::extension::TodoEvent;

use super::*;

const MIN: u64 = 60_000;

fn hum() -> Actor {
    Actor {
        kind: ActorKind::Ext,
        id: "ext:hum".into(),
        parent: None,
    }
}

fn daemon_ctx(h: &Harness) -> Ctx {
    Ctx {
        actor: Actor::daemon(),
        bus: h.ctx.bus.clone(),
        touches: h.ctx.touches.clone(),
    }
}

struct Stub {
    connected: bool,
    waiting: Cell<u32>,
}

impl Judge for Stub {
    fn connected(&self, _holder: &Actor) -> bool {
        self.connected
    }

    fn report_waits(&self, _lease: &Lease) -> bool {
        let left = self.waiting.get();
        self.waiting.set(left.saturating_sub(1));
        left > 0
    }
}

fn away() -> Stub {
    Stub {
        connected: false,
        waiting: Cell::new(0),
    }
}

async fn owned_by_hum(h: &Harness, by: Actor) -> u32 {
    let todo = made(h, json!({"title": "t"})).await;
    let id = u32::try_from(todo["id"].as_u64().unwrap()).unwrap();
    h.call_as(
        by,
        "todo.assign",
        json!({"id": id, "owner": owner_of(&hum())}),
    )
    .await
    .unwrap();
    id
}

#[tokio::test]
async fn hu3_assign_to_an_extension_starts_a_hold_and_keeps_handed_by() {
    let dir = tempfile::tempdir().unwrap();
    let h = Harness::new(dir.path());
    let id = owned_by_hum(&h, agent("a")).await;
    let first = h.todos.lease(id).unwrap().unwrap();
    assert_eq!(first.holder, hum());
    assert_eq!(first.handed_by, agent("a"));
    assert_eq!(
        h.call("todo.get", json!({"id": id})).await.unwrap()["owner"],
        owner_of(&hum())
    );

    h.call(
        "todo.assign",
        json!({"id": id, "owner": owner_of(&Actor::user())}),
    )
    .await
    .unwrap();
    h.call("todo.assign", json!({"id": id, "owner": owner_of(&hum())}))
        .await
        .unwrap();
    let second = h.todos.lease(id).unwrap().unwrap();
    assert_eq!(second.handed_by, Actor::user());
    assert_ne!(second.hold, first.hold);

    let other = owned_by_hum(&h, Actor::user()).await;
    assert!(h.todos.lease(other).unwrap().unwrap().hold > second.hold);
}

#[tokio::test]
async fn hu3_a_live_connection_renews_the_lease() {
    let dir = tempfile::tempdir().unwrap();
    let h = Harness::new(dir.path());
    let id = owned_by_hum(&h, Actor::user()).await;
    let live = Stub {
        connected: true,
        waiting: Cell::new(0),
    };
    for _ in 0..5 {
        assert!(
            h.todos
                .advance(&daemon_ctx(&h), 20 * MIN, &live)
                .unwrap()
                .is_empty()
        );
    }
    assert_eq!(h.todos.lease(id).unwrap().unwrap().idle_ms, 0);

    assert!(
        h.todos
            .advance(&daemon_ctx(&h), 9 * MIN, &away())
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        h.todos
            .advance(&daemon_ctx(&h), MIN, &away())
            .unwrap()
            .len(),
        1
    );
}

#[tokio::test]
async fn hu3_sleep_and_quit_do_not_count_toward_the_lease() {
    let dir = tempfile::tempdir().unwrap();
    let id;
    {
        let h = Harness::new(dir.path());
        id = owned_by_hum(&h, Actor::user()).await;
        assert!(
            h.todos
                .advance(&daemon_ctx(&h), 9 * MIN, &away())
                .unwrap()
                .is_empty()
        );
    }
    let h = Harness::new(dir.path());
    assert_eq!(h.todos.lease(id).unwrap().unwrap().idle_ms, 9 * MIN);
    assert!(
        h.todos
            .advance(&daemon_ctx(&h), 0, &away())
            .unwrap()
            .is_empty()
    );
    assert!(
        h.todos
            .advance(&daemon_ctx(&h), MIN - 1, &away())
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        h.todos.advance(&daemon_ctx(&h), 1, &away()).unwrap().len(),
        1
    );
}

#[tokio::test]
async fn hu3_a_waiting_report_renews_instead_of_lapsing() {
    let dir = tempfile::tempdir().unwrap();
    let h = Harness::new(dir.path());
    let id = owned_by_hum(&h, Actor::user()).await;
    let waits_once = Stub {
        connected: false,
        waiting: Cell::new(1),
    };
    assert!(
        h.todos
            .advance(&daemon_ctx(&h), 10 * MIN, &waits_once)
            .unwrap()
            .is_empty()
    );
    let lease = h.todos.lease(id).unwrap().unwrap();
    assert_eq!(lease.idle_ms, 0);
    assert_eq!(lease.holder, hum());
    assert!(
        h.todos
            .advance(&daemon_ctx(&h), 9 * MIN, &waits_once)
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        h.todos
            .advance(&daemon_ctx(&h), MIN, &waits_once)
            .unwrap()
            .len(),
        1
    );
}

#[tokio::test]
async fn hu3_a_lapse_returns_the_todo_to_handed_by() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = Harness::new(dir.path());
    let id = owned_by_hum(&h, agent("a")).await;
    let hold = h.todos.lease(id).unwrap().unwrap().hold;
    h.events();
    let lapsed = h.todos.advance(&daemon_ctx(&h), 10 * MIN, &away()).unwrap();
    assert_eq!(lapsed.len(), 1);
    assert_eq!((lapsed[0].hold, &lapsed[0].holder), (hold, &hum()));
    assert_eq!(lapsed[0].todo.owner, Some(agent("a")));
    assert_eq!(h.events(), [format!("todo.updated {id}")]);
    assert_eq!(h.todos.lease(id).unwrap(), None);
    assert_eq!(
        h.call("todo.get", json!({"id": id})).await.unwrap()["owner"],
        owner_of(&agent("a"))
    );
}

#[tokio::test]
async fn hu3_a_lease_exists_only_while_the_extension_owns_the_open_todo() {
    let dir = tempfile::tempdir().unwrap();
    let h = Harness::new(dir.path());
    let id = owned_by_hum(&h, Actor::user()).await;
    h.call(
        "todo.assign",
        json!({"id": id, "owner": owner_of(&agent("a"))}),
    )
    .await
    .unwrap();
    assert_eq!(h.todos.lease(id).unwrap(), None);

    let done = owned_by_hum(&h, Actor::user()).await;
    h.call("todo.complete", json!({"id": done})).await.unwrap();
    assert_eq!(h.todos.lease(done).unwrap(), None);
    assert!(
        h.todos
            .advance(&daemon_ctx(&h), 20 * MIN, &away())
            .unwrap()
            .is_empty()
    );

    let created = made(&h, json!({"title": "c", "owner": owner_of(&hum())})).await;
    let created = u32::try_from(created["id"].as_u64().unwrap()).unwrap();
    assert!(h.todos.lease(created).unwrap().is_some());
}

#[tokio::test]
async fn hu70_a_todo_created_owned_by_hum_hears_owned() {
    let dir = tempfile::tempdir().unwrap();
    let h = Harness::new(dir.path());
    let created = made(&h, json!({"title": "c", "owner": owner_of(&hum())})).await;
    let id = u32::try_from(created["id"].as_u64().unwrap()).unwrap();
    let hold = h.todos.lease(id).unwrap().unwrap().hold;
    let heard = h.todos.take_notices();
    assert_eq!(heard.len(), 1);
    assert_eq!(
        (
            heard[0].event,
            heard[0].todo,
            &heard[0].holder,
            heard[0].hold
        ),
        (TodoEvent::Owned, id, &hum(), hold)
    );
    made(&h, json!({"title": "plain"})).await;
    assert!(h.todos.take_notices().is_empty());
}

#[tokio::test]
async fn hu4_a_new_owner_hears_owned_and_the_holder_hears_taken_unless_it_made_the_change() {
    let dir = tempfile::tempdir().unwrap();
    let h = Harness::new(dir.path());
    let id = owned_by_hum(&h, Actor::user()).await;
    let hold = h.todos.lease(id).unwrap().unwrap().hold;
    let heard = h.todos.take_notices();
    assert_eq!(heard.len(), 1);
    assert_eq!(
        (heard[0].event, &heard[0].holder, heard[0].hold),
        (TodoEvent::Owned, &hum(), hold)
    );

    h.call_as(
        agent("a"),
        "todo.assign",
        json!({"id": id, "owner": owner_of(&agent("a"))}),
    )
    .await
    .unwrap();
    let heard = h.todos.take_notices();
    assert_eq!(heard.len(), 1);
    assert_eq!(
        (heard[0].event, &heard[0].holder, heard[0].hold),
        (TodoEvent::Taken, &hum(), hold)
    );

    owned_by_hum(&h, Actor::user()).await;
    h.todos.take_notices();
    h.call_as(hum(), "todo.assign", json!({"id": id, "owner": null}))
        .await
        .unwrap();
    assert!(h.todos.take_notices().is_empty());
}
