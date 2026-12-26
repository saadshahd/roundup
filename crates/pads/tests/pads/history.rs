use super::*;

async fn read_at(rig: &Rig, revision: u64) -> Result<Value, rpc::RpcError> {
    rig.call(
        &user(),
        "pad.read",
        json!({"name": "notes", "revision": revision}),
    )
    .await
}

async fn rename(rig: &Rig, name: &str, new_name: &str) {
    let pad = rig.ok(&user(), "pad.read", json!({"name": name})).await;
    let params =
        json!({"name": name, "newName": new_name, "expectedIncarnation": pad["incarnation"]});
    rig.ok(&user(), "pad.rename", params).await;
}

async fn write(rig: &Rig, who: &Actor, text: &str) {
    rig.ok(who, "pad.write", json!({"name": "notes", "text": text}))
        .await;
}

#[tokio::test]
async fn p18_a_changed_text_retains_the_replaced_one() {
    for method in ["pad.write", "pad.append", "pad.appendSection"] {
        let rig = Rig::new();
        rig.create("notes", "## Plan\none\n").await;
        let params = match method {
            "pad.write" => json!({"name": "notes", "text": "two"}),
            "pad.append" => json!({"name": "notes", "text": "more"}),
            _ => json!({"name": "notes", "heading": "Plan", "text": "more"}),
        };
        let changed = rig.ok(&agent("b"), method, params).await;
        assert_eq!(changed["revision"], 2, "{method}");

        let old = read_at(&rig, 1).await.unwrap();
        assert_eq!(old["text"], "## Plan\none\n", "{method}");
        assert_eq!(old["writtenBy"]["id"], "a");
        assert_eq!(old["current"], false);
        let live = read_at(&rig, 2).await.unwrap();
        assert_eq!(live["text"], changed["text"]);
        assert_eq!(live["writtenBy"]["id"], "b");
        assert_eq!(live["current"], true);
    }
}

#[tokio::test]
async fn p18_an_equal_write_retains_nothing() {
    let rig = Rig::new();
    rig.create("notes", "one").await;
    write(&rig, &agent("b"), "one").await;
    rig.ok(
        &agent("b"),
        "pad.append",
        json!({"name": "notes", "text": ""}),
    )
    .await;
    rig.ok(
        &agent("b"),
        "pad.setVisibility",
        json!({"name": "notes", "visibility": "shown"}),
    )
    .await;
    rename(&rig, "notes", "other").await;
    rename(&rig, "other", "notes").await;
    let pad = read_at(&rig, 1).await.unwrap();
    assert_eq!(pad["current"], true);
    assert_eq!(pad["writtenBy"]["id"], "a");
    assert_eq!(read_at(&rig, 2).await.unwrap_err().code, code::NOT_FOUND);
}

#[tokio::test]
async fn p18_read_returns_an_earlier_revision() {
    let rig = Rig::new();
    rig.create("notes", "r1").await;
    write(&rig, &agent("b"), "r2").await;
    write(&rig, &agent("c"), "r3").await;

    let two = read_at(&rig, 2).await.unwrap();
    assert_eq!(two["text"], "r2");
    assert_eq!(two["revision"], 2);
    assert_eq!(two["writtenBy"]["id"], "b");
    assert_eq!(two["current"], false);
    let three = read_at(&rig, 3).await.unwrap();
    assert_eq!(three["text"], "r3");
    assert_eq!(three["current"], true);

    let plain = rig.ok(&user(), "pad.read", json!({"name": "notes"})).await;
    assert!(plain.get("writtenBy").is_none() && plain.get("current").is_none());

    let before = rig.touches.history("pad:notes").unwrap().len();
    rig.ok(
        &user(),
        "pad.read",
        json!({"name": "notes", "revision": 1, "touch": false}),
    )
    .await;
    assert_eq!(rig.touches.history("pad:notes").unwrap().len(), before);
    read_at(&rig, 1).await.unwrap();
    let history = rig.touches.history("pad:notes").unwrap();
    assert_eq!(history.len(), before + 1);
    assert_eq!(history[history.len() - 1].verb, Verb::Read);

    let stale = rig
        .fail(
            &user(),
            "pad.write",
            json!({"name": "notes", "text": "x", "expectedRevision": 2}),
        )
        .await;
    assert_eq!(stale.code, code::CONFLICT);
}

#[tokio::test]
async fn p18_an_unknown_revision_is_not_found() {
    let rig = Rig::new();
    rig.create("notes", "r1").await;
    write(&rig, &agent("b"), "r2").await;
    for revision in [0, 3] {
        let err = read_at(&rig, revision).await.unwrap_err();
        assert_eq!(err.code, code::NOT_FOUND);
        assert!(err.message.contains("revision 2"), "{}", err.message);
    }
}

#[tokio::test]
async fn p18_rounds_survive_further_writes_reopen_and_rename() {
    let rig = Rig::new();
    rig.create("notes", "r1").await;
    write(&rig, &agent("b"), "r2").await;
    for n in 0..1000 {
        write(&rig, &agent("c"), &format!("later {n}")).await;
    }
    assert_eq!(read_at(&rig, 1).await.unwrap()["text"], "r1");
    assert_eq!(read_at(&rig, 2).await.unwrap()["text"], "r2");
    assert_eq!(read_at(&rig, 2).await.unwrap()["writtenBy"]["id"], "b");

    let reopened = Pads::open(rig.dir.path(), rig.bus.clone()).unwrap();
    let rig = Rig {
        pads: reopened,
        ..rig
    };
    rename(&rig, "notes", "moved").await;
    let old = rig
        .ok(&user(), "pad.read", json!({"name": "moved", "revision": 2}))
        .await;
    assert_eq!(old["text"], "r2");
    assert_eq!(old["writtenBy"]["id"], "b");
}

#[tokio::test]
async fn p18_a_removed_pad_takes_its_rounds_and_a_recreated_one_starts_clean() {
    let rig = Rig::new();
    rig.create("notes", "r1").await;
    write(&rig, &agent("b"), "r2").await;
    rig.ok(&user(), "pad.delete", delete("notes")).await;
    for revision in [1, 2] {
        assert_eq!(
            read_at(&rig, revision).await.unwrap_err().code,
            code::NOT_FOUND
        );
    }
    rig.create("notes", "fresh").await;
    assert_eq!(read_at(&rig, 1).await.unwrap()["text"], "fresh");
    assert_eq!(read_at(&rig, 2).await.unwrap_err().code, code::NOT_FOUND);
}

#[tokio::test]
async fn p18_a_rejected_call_retains_nothing() {
    let rig = Rig::new();
    rig.create("notes", "## Plan\nr1\n").await;
    let guard = json!({"name": "notes", "text": "x", "expectedRevision": 9});
    assert_eq!(
        rig.fail(&user(), "pad.write", guard).await.code,
        code::CONFLICT
    );
    let heading = json!({"name": "notes", "heading": "Nope", "text": "x"});
    rig.fail(&user(), "pad.appendSection", heading).await;
    let missing = json!({"name": "absent", "text": "x"});
    assert_eq!(
        rig.fail(&user(), "pad.write", missing).await.code,
        code::NOT_FOUND
    );
    assert_eq!(read_at(&rig, 1).await.unwrap()["current"], true);
    assert_eq!(read_at(&rig, 2).await.unwrap_err().code, code::NOT_FOUND);
}

#[tokio::test]
async fn p18_write_and_read_cost_does_not_grow_with_history() {
    async fn median(rig: &Rig) -> std::time::Duration {
        let mut runs = Vec::new();
        for n in 0..9 {
            let start = std::time::Instant::now();
            write(rig, &agent("b"), &format!("probe {n}")).await;
            rig.ok(&user(), "pad.read", json!({"name": "notes"})).await;
            runs.push(start.elapsed());
        }
        runs.sort();
        runs[4]
    }
    let (few, many) = (Rig::new(), Rig::new());
    for (rig, rounds) in [(&few, 10), (&many, 1000)] {
        rig.create("notes", "r1").await;
        for n in 0..rounds {
            write(rig, &agent("b"), &format!("round {n}")).await;
        }
    }
    let (few, many) = (median(&few).await, median(&many).await);
    assert!(
        many.as_secs_f64() <= few.as_secs_f64() * 1.1 + 0.002,
        "{many:?} vs {few:?}"
    );
}
