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
