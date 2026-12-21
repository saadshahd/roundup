use super::*;

async fn need(rig: &Rig, actor: &Actor, params: Value) -> Value {
    rig.ok(actor, "pad.need", params).await
}

async fn listed(rig: &Rig, name: &str) -> Value {
    let rows = rig.ok(&Actor::user(), "pad.list", json!({})).await;
    rows.as_array()
        .unwrap()
        .iter()
        .find(|row| row["name"] == name)
        .unwrap()["need"]
        .clone()
}

#[tokio::test]
async fn pa1_an_agent_need_shows_on_pad_list() {
    let rig = Rig::new();
    rig.create("notes", "x").await;
    let made = need(
        &rig,
        &agent("a"),
        json!({"name": "notes", "kind": "pick", "why": "choose the layout"}),
    )
    .await;
    let row = listed(&rig, "notes").await;
    assert_eq!(made["need"], row);
    assert_eq!(row["kind"], "pick");
    assert_eq!(row["why"], "choose the layout");
    assert_eq!(row["by"]["id"], "a");
    assert!(row["at"].as_i64().unwrap() > 0);
}

#[tokio::test]
async fn pa1_a_second_need_replaces_the_first() {
    let rig = Rig::new();
    rig.create("notes", "x").await;
    need(
        &rig,
        &agent("a"),
        json!({"name": "notes", "kind": "pick", "why": "one"}),
    )
    .await;
    need(
        &rig,
        &agent("b"),
        json!({"name": "notes", "kind": "read", "why": "two"}),
    )
    .await;
    let row = listed(&rig, "notes").await;
    assert_eq!(
        (&row["kind"], &row["why"], &row["by"]["id"]),
        (&json!("read"), &json!("two"), &json!("b"))
    );
}

#[tokio::test]
async fn pa1_kind_null_clears_the_need() {
    let rig = Rig::new();
    rig.create("notes", "x").await;
    need(
        &rig,
        &agent("a"),
        json!({"name": "notes", "kind": "read", "why": "one"}),
    )
    .await;
    need(&rig, &Actor::user(), json!({"name": "notes", "kind": null})).await;
    assert_eq!(listed(&rig, "notes").await, Value::Null);
}

#[tokio::test]
async fn pa1_a_long_why_or_an_unknown_kind_is_refused() {
    let rig = Rig::new();
    rig.create("notes", "x").await;
    need(
        &rig,
        &agent("a"),
        json!({"name": "notes", "kind": "read", "why": "keep"}),
    )
    .await;
    let long = rig
        .fail(
            &agent("a"),
            "pad.need",
            json!({"name": "notes", "kind": "read", "why": "x".repeat(81)}),
        )
        .await;
    let unknown = rig
        .fail(
            &agent("a"),
            "pad.need",
            json!({"name": "notes", "kind": "glance", "why": "y"}),
        )
        .await;
    assert_eq!(
        (long.code, unknown.code),
        (code::INVALID_PARAMS, code::INVALID_PARAMS)
    );
    need(
        &rig,
        &agent("a"),
        json!({"name": "notes", "kind": "read", "why": "x".repeat(80)}),
    )
    .await;
    assert_eq!(listed(&rig, "notes").await["why"], "x".repeat(80));
}

#[tokio::test]
async fn pa2_the_users_read_touch_clears_a_read_need() {
    let rig = Rig::new();
    rig.create("notes", "x").await;
    need(
        &rig,
        &agent("a"),
        json!({"name": "notes", "kind": "read", "why": "read me"}),
    )
    .await;
    rig.ok(&Actor::user(), "pad.read", json!({"name": "notes"}))
        .await;
    assert_eq!(listed(&rig, "notes").await, Value::Null);
}

#[tokio::test]
async fn pa2_an_agents_read_or_an_untouched_read_keeps_the_need() {
    let rig = Rig::new();
    rig.create("notes", "x").await;
    need(
        &rig,
        &agent("a"),
        json!({"name": "notes", "kind": "read", "why": "read me"}),
    )
    .await;
    rig.ok(&agent("a"), "pad.read", json!({"name": "notes"}))
        .await;
    rig.ok(
        &Actor::user(),
        "pad.read",
        json!({"name": "notes", "touch": false}),
    )
    .await;
    assert_eq!(listed(&rig, "notes").await["why"], "read me");
}

#[tokio::test]
async fn pa2_a_read_touch_keeps_a_pick_need() {
    let rig = Rig::new();
    rig.create("notes", "x").await;
    need(
        &rig,
        &agent("a"),
        json!({"name": "notes", "kind": "pick", "why": "choose"}),
    )
    .await;
    rig.ok(&Actor::user(), "pad.read", json!({"name": "notes"}))
        .await;
    assert_eq!(listed(&rig, "notes").await["kind"], "pick");
}

#[tokio::test]
async fn pa2_a_rewrite_rename_or_move_keeps_the_need() {
    let rig = Rig::new();
    rig.create("notes", "x").await;
    let marked = need(
        &rig,
        &agent("a"),
        json!({"name": "notes", "kind": "read", "why": "read me"}),
    )
    .await["need"]
        .clone();
    rig.ok(
        &agent("a"),
        "pad.write",
        json!({"name": "notes", "text": "y"}),
    )
    .await;
    rig.ok(
        &agent("a"),
        "pad.append",
        json!({"name": "notes", "text": "z"}),
    )
    .await;
    let read = rig
        .ok(&agent("a"), "pad.read", json!({"name": "notes"}))
        .await;
    rig.ok(
        &agent("a"),
        "pad.rename",
        json!({"name": "notes", "newName": "plan", "expectedIncarnation": read["incarnation"]}),
    )
    .await;
    rig.ok(
        &agent("a"),
        "pad.move",
        json!({"name": "plan", "home": null}),
    )
    .await;
    assert_eq!(listed(&rig, "plan").await, marked);
}

fn reply(to: &str, reply_to: Option<u32>, at: i64) -> EventData {
    EventData::MessageSent(Box::new(contracts::message::Message {
        id: 9,
        from: Actor::user(),
        to: to.into(),
        kind: contracts::message::MessageKind::Note,
        body: "picked B".into(),
        reply_to,
        status: contracts::message::MessageStatus::Pending,
        reason: None,
        waiting: None,
        resent: false,
        at,
    }))
}

#[tokio::test]
async fn pa23_a_reply_to_the_agent_clears_the_needs_it_set_before_the_reply() {
    let rig = Rig::new();
    for name in ["picked", "other"] {
        rig.create(name, "x").await;
    }
    let (picked, other) = (
        json!({"name": "picked", "kind": "pick", "why": "layout"}),
        json!({"name": "other", "kind": "read", "why": "read me"}),
    );
    need(&rig, &agent("a"), picked).await;
    need(&rig, &agent("b"), other).await;
    let ctx = Ctx {
        actor: Actor::daemon(),
        bus: rig.bus.clone(),
        touches: Arc::clone(&rig.touches),
    };
    let pads = Arc::new(Pads::open(rig.dir.path(), rig.bus.clone()).unwrap());
    pads.start_answer_clear(ctx, || Ok(Vec::new()));
    let mut events = rig.bus.subscribe();
    let after = i64::MAX / 2;
    for data in [
        reply("a", None, after),
        reply("c", Some(3), after),
        reply("a", Some(3), 0),
    ] {
        rig.bus.emit(Actor::user(), data);
    }
    rig.bus.emit(Actor::user(), reply("a", Some(3), after));
    let changed = tokio::time::timeout(std::time::Duration::from_secs(5), async {
        loop {
            if let EventData::PadChanged(pad) = events.recv().await.unwrap().data {
                break pad.name;
            }
        }
    })
    .await
    .unwrap();
    assert_eq!(changed, "picked");
    assert_eq!(listed(&rig, "picked").await, Value::Null);
    assert_eq!(listed(&rig, "other").await["by"]["id"], "b");
}

#[tokio::test]
async fn pa24_a_lagged_bus_still_clears_the_needs_a_reply_answered() {
    let rig = Rig::new();
    for name in ["picked"] {
        rig.create(name, "x").await;
    }
    need(
        &rig,
        &agent("a"),
        json!({"name": "picked", "kind": "pick", "why": "layout"}),
    )
    .await;
    let ctx = Ctx {
        actor: Actor::daemon(),
        bus: rig.bus.clone(),
        touches: Arc::clone(&rig.touches),
    };
    let pads = Arc::new(Pads::open(rig.dir.path(), rig.bus.clone()).unwrap());
    let sent = Arc::new(std::sync::Mutex::new(Vec::new()));
    let rescan = Arc::clone(&sent);
    let mut changes = rig.bus.subscribe();
    pads.start_answer_clear(ctx, move || Ok(rescan.lock().unwrap().clone()));
    let EventData::MessageSent(answer) = reply("a", Some(3), i64::MAX / 2) else {
        unreachable!()
    };
    sent.lock().unwrap().push(*answer);
    for _ in 0..100_000 {
        rig.bus.emit(
            Actor::user(),
            EventData::PadChanged(contracts::pad::PadName {
                name: "noise".into(),
            }),
        );
    }
    let changed = tokio::time::timeout(std::time::Duration::from_secs(5), async {
        loop {
            match changes.recv().await {
                Ok(event) => {
                    if let EventData::PadChanged(pad) = event.data
                        && pad.name == "picked"
                    {
                        break;
                    }
                }
                Err(_) => continue,
            }
        }
    })
    .await;
    assert!(changed.is_ok());
    assert_eq!(listed(&rig, "picked").await, Value::Null);
}
