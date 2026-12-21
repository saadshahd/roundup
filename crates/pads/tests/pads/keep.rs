use super::*;

async fn kept(rig: &Rig, name: &str) -> bool {
    let rows = rig.ok(&Actor::user(), "pad.list", json!({})).await;
    rows.as_array()
        .unwrap()
        .iter()
        .find(|row| row["name"] == name)
        .unwrap()["kept"]
        .as_bool()
        .unwrap()
}

#[tokio::test]
async fn pa9_the_user_and_an_agent_keep_and_unkeep_and_the_row_shows_it() {
    let rig = Rig::new();
    rig.create("notes", "x").await;
    assert!(!kept(&rig, "notes").await);
    for actor in [Actor::user(), agent("b")] {
        let pad = rig
            .ok(&actor, "pad.keep", json!({"name": "notes", "kept": true}))
            .await;
        assert_eq!(pad["kept"], true);
        assert!(kept(&rig, "notes").await);
        rig.ok(&actor, "pad.keep", json!({"name": "notes", "kept": false}))
            .await;
        assert!(!kept(&rig, "notes").await);
    }
}

#[tokio::test]
async fn pa9_keeping_leaves_the_revision_and_the_text_alone() {
    let rig = Rig::new();
    rig.create("notes", "x").await;
    let before = rig
        .ok(&Actor::user(), "pad.read", json!({"name": "notes"}))
        .await;
    rig.ok(
        &Actor::user(),
        "pad.keep",
        json!({"name": "notes", "kept": true}),
    )
    .await;
    let after = rig
        .ok(&Actor::user(), "pad.read", json!({"name": "notes"}))
        .await;
    assert_eq!(before["revision"], after["revision"]);
    assert_eq!(before["text"], after["text"]);
}

#[tokio::test]
async fn pa25_pad_keep_without_kept_keeps_the_pad() {
    let rig = Rig::new();
    rig.create("notes", "x").await;
    for actor in [Actor::user(), agent("b")] {
        rig.ok(&actor, "pad.keep", json!({"name": "notes", "kept": false}))
            .await;
        let pad = rig.ok(&actor, "pad.keep", json!({"name": "notes"})).await;
        assert_eq!(pad["kept"], true);
        assert!(kept(&rig, "notes").await);
    }
    rig.ok(
        &Actor::user(),
        "pad.keep",
        json!({"name": "notes", "kept": false}),
    )
    .await;
    assert!(!kept(&rig, "notes").await);
}

#[tokio::test]
async fn pa25_a_non_boolean_kept_is_invalid_params() {
    let rig = Rig::new();
    rig.create("notes", "x").await;
    let err = rig
        .fail(
            &Actor::user(),
            "pad.keep",
            json!({"name": "notes", "kept": "yes"}),
        )
        .await;
    assert_eq!(err.code, rpc::code::INVALID_PARAMS);
    assert!(!kept(&rig, "notes").await);
}
