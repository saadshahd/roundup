#![allow(clippy::unwrap_used, clippy::expect_used)]
#![allow(clippy::panic, clippy::indexing_slicing)]
#[path = "pads/creator.rs"]
mod creator;
#[path = "pads/deletion_keys.rs"]
mod deletion_keys;
#[path = "pads/export_images.rs"]
mod export_images;
#[path = "pads/history.rs"]
mod history;
#[path = "pads/homes.rs"]
mod homes;
#[path = "pads/keep.rs"]
mod keep;
#[path = "pads/list_rows.rs"]
mod list_rows;
#[path = "pads/missing.rs"]
mod missing;
#[path = "pads/need.rs"]
mod need;
#[path = "pads/pick.rs"]
mod pick;
#[path = "pads/round_trip.rs"]
mod round_trip;
#[path = "pads/sections.rs"]
mod sections;
#[path = "pads/visibility.rs"]
mod visibility;
use contracts::{Actor, ActorKind, EventData, Verb};
use pads::{PadDeletion, PadSourceState, Pads, source, source_state};
use provenance::Touches;
use rpc::{Bus, Ctx, Module, code};
use serde_json::{Value, json};
use std::sync::Arc;
use tempfile::TempDir;

fn delete(name: &str) -> Value {
    json!({"name": name, "operation": "k"})
}

fn agent(id: &str) -> Actor {
    Actor {
        kind: ActorKind::Agent,
        id: id.into(),
        parent: None,
    }
}

struct Rig {
    pads: Pads,
    bus: Bus,
    touches: Arc<Touches>,
    dir: TempDir,
}

impl Rig {
    fn new() -> Self {
        let dir = TempDir::new().unwrap();
        let bus = Bus::new();
        Self {
            pads: Pads::open(dir.path(), bus.clone()).unwrap(),
            bus,
            touches: Arc::new(Touches::in_memory().unwrap()),
            dir,
        }
    }

    async fn call(
        &self,
        actor: &Actor,
        method: &str,
        params: Value,
    ) -> Result<Value, rpc::RpcError> {
        let ctx = Ctx {
            actor: actor.clone(),
            bus: self.bus.clone(),
            touches: Arc::clone(&self.touches),
        };
        self.pads.call(&ctx, method, params).await
    }

    fn store_row(&self, name: &str) {
        rusqlite::Connection::open(self.dir.path().join("project.db"))
            .unwrap()
            .execute(
                "INSERT INTO pads (key, name, text, updated_at) VALUES (?1, ?1, 'orig', 0)",
                [name.to_string()],
            )
            .unwrap();
    }

    async fn create(&self, name: &str, text: &str) {
        let params = json!({"name": name, "text": text});
        self.ok(&agent("a"), "pad.create", params).await;
    }

    async fn ok(&self, actor: &Actor, method: &str, params: Value) -> Value {
        self.call(actor, method, params).await.unwrap()
    }

    async fn fail(&self, actor: &Actor, method: &str, params: Value) -> rpc::RpcError {
        self.call(actor, method, params).await.unwrap_err()
    }
}

#[tokio::test]
async fn p1_create_stores_text_and_logs_a_write() {
    let rig = Rig::new();
    let mut events = rig.bus.subscribe();
    let a = agent("a");

    let pad = rig
        .ok(&a, "pad.create", json!({"name": "notes", "text": "hi"}))
        .await;

    assert_eq!(pad["text"], "hi");
    let duplicate = rig.fail(&a, "pad.create", json!({"name": "notes"})).await;
    assert_eq!(duplicate.code, code::CONFLICT);
    let EventData::PadChanged(changed) = events.try_recv().unwrap().data else {
        panic!("expected pad.changed");
    };
    assert_eq!(changed.name, "notes");
    let history = rig.touches.history("pad:notes").unwrap();
    assert_eq!(history.len(), 1);
    assert_eq!(history[0].verb, Verb::Wrote);
}

#[tokio::test]
async fn p2_any_actor_rewrites_and_appends() {
    for caller in [user(), agent("a"), agent("b")] {
        let rig = Rig::new();
        rig.ok(
            &agent("a"),
            "pad.create",
            json!({"name": "notes", "text": "one"}),
        )
        .await;
        let mut events = rig.bus.subscribe();
        rig.ok(
            &caller,
            "pad.write",
            json!({"name": "notes", "text": "two"}),
        )
        .await;
        rig.ok(
            &caller,
            "pad.append",
            json!({"name": "notes", "text": "+more"}),
        )
        .await;
        let pad = rig.ok(&caller, "pad.read", json!({"name": "notes"})).await;
        assert_eq!(pad["text"], "two+more");
        assert_eq!(pad["revision"], 3);
        for _ in 0..2 {
            assert!(matches!(
                events.try_recv().unwrap().data,
                EventData::PadChanged(_)
            ));
        }
        let history = rig.touches.history("pad:notes").unwrap();
        assert_eq!(history[1].actor, caller);
        assert_eq!(history[2].actor, caller);
        assert_eq!(history[1].verb, Verb::Wrote);
        assert_eq!(history[2].verb, Verb::Wrote);
    }
}

#[tokio::test]
async fn p3_list_is_ordered_and_read_is_logged() {
    let rig = Rig::new();
    let a = agent("a");
    for name in ["c", "a", "b"] {
        rig.ok(&a, "pad.create", json!({"name": name, "text": name}))
            .await;
    }

    let listed = rig.ok(&a, "pad.list", Value::Null).await;
    let names: Vec<_> = listed
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["a", "b", "c"]);
    let read = rig.ok(&a, "pad.read", json!({"name": "b"})).await;
    assert_eq!(
        (read["name"].as_str(), read["text"].as_str()),
        (Some("b"), Some("b"))
    );
    rig.ok(&a, "pad.read", json!({"name": "a"})).await;
    let verbs: Vec<_> = rig
        .touches
        .history("pad:a")
        .unwrap()
        .iter()
        .map(|t| t.verb)
        .collect();
    assert_eq!(verbs, [Verb::Wrote, Verb::Read]);
    let missing = rig.fail(&a, "pad.read", json!({"name": "zzz"})).await;
    assert_eq!(missing.code, code::NOT_FOUND);
}

#[tokio::test]
async fn u9099a_a_read_with_touch_false_logs_no_touch() {
    let rig = Rig::new();
    let a = agent("a");
    rig.ok(&a, "pad.create", json!({"name": "a", "text": "a"}))
        .await;
    let read = rig
        .ok(&a, "pad.read", json!({"name": "a", "touch": false}))
        .await;
    assert_eq!(read["text"], "a");
    let verbs: Vec<_> = rig
        .touches
        .history("pad:a")
        .unwrap()
        .iter()
        .map(|t| t.verb)
        .collect();
    assert_eq!(verbs, [Verb::Wrote]);
}

#[tokio::test]
async fn p8_bad_names_are_invalid_params_for_every_method() {
    let rig = Rig::new();
    let a = agent("a");
    let path = rig.dir.path().join("out.md");
    for method in [
        "pad.create",
        "pad.read",
        "pad.write",
        "pad.append",
        "pad.delete",
        "pad.export",
    ] {
        for name in ["", "a/b", "a\\b", "..", ".hidden", "a..b", "a\0b"] {
            let err = rig
                .fail(
                    &a,
                    method,
                    json!({"name": name, "text": "x", "owner": a, "path": path, "operation": "k"}),
                )
                .await;
            assert_eq!(err.code, code::INVALID_PARAMS, "{method} {name:?}");
            assert!(
                err.message.contains("invalid pad name"),
                "{method} {name:?}: {}",
                err.message
            );
        }
    }
}

fn user() -> Actor {
    Actor::user()
}

#[tokio::test]
async fn p7_pads_keep_home_and_text_after_reopening() {
    let dir = TempDir::new().unwrap();
    let (a, b) = (agent("a"), agent("b"));
    let touches = Arc::new(Touches::in_memory().unwrap());
    let call = |pads: Pads, actor: Actor, method: &'static str, params: Value| {
        let ctx = Ctx {
            actor,
            bus: Bus::new(),
            touches: Arc::clone(&touches),
        };
        async move { pads.call(&ctx, method, params).await.unwrap() }
    };
    call(
        Pads::open(dir.path(), Bus::new()).unwrap(),
        a.clone(),
        "pad.create",
        json!({"name": "notes", "text": "n1"}),
    )
    .await;
    call(
        Pads::open(dir.path(), Bus::new()).unwrap(),
        b.clone(),
        "pad.create",
        json!({"name": "plan", "text": "n2"}),
    )
    .await;

    call(
        Pads::open(dir.path(), Bus::new()).unwrap(),
        b.clone(),
        "pad.move",
        json!({"name": "notes", "home": "home"}),
    )
    .await;

    let reopened = Pads::open(dir.path(), Bus::new()).unwrap();
    let listed = call(reopened, a.clone(), "pad.list", Value::Null).await;

    let pads = listed.as_array().unwrap();
    let names: Vec<_> = pads.iter().map(|p| p["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["notes", "plan"]);
    assert_eq!(
        pads.iter()
            .map(|pad| pad["home"].clone())
            .collect::<Vec<_>>(),
        [json!("home"), Value::Null]
    );
    for (name, text) in [("notes", "n1"), ("plan", "n2")] {
        let read = call(
            Pads::open(dir.path(), Bus::new()).unwrap(),
            a.clone(),
            "pad.read",
            json!({"name": name}),
        )
        .await;
        assert_eq!(read["text"], text);
    }
}

#[tokio::test]
async fn p9_any_actor_deletes() {
    for caller in [user(), agent("a"), agent("b")] {
        let rig = Rig::new();
        rig.ok(
            &agent("a"),
            "pad.create",
            json!({"name": "notes", "text": "original"}),
        )
        .await;
        rig.ok(
            &agent("a"),
            "pad.write",
            json!({"name":"notes","text":"committed before delete"}),
        )
        .await;
        let db = rusqlite::Connection::open(rig.dir.path().join("project.db")).unwrap();
        let original = source(&db, "notes").unwrap().unwrap();
        let mut events = rig.bus.subscribe();
        rig.ok(&caller, "pad.delete", delete("notes")).await;
        let cause = PadDeletion::User;
        assert_eq!(
            source_state(&db, original.incarnation).unwrap(),
            PadSourceState::Deleted(cause)
        );
        assert_eq!(
            rig.fail(&caller, "pad.read", json!({"name": "notes"}))
                .await
                .code,
            code::NOT_FOUND
        );
        for method in ["pad.write", "pad.append"] {
            assert_eq!(
                rig.fail(
                    &agent("a"),
                    method,
                    json!({"name":"notes","text":"after delete"})
                )
                .await
                .code,
                code::NOT_FOUND
            );
        }
        let reopened = Pads::open(rig.dir.path(), rig.bus.clone()).unwrap();
        let ctx = Ctx {
            actor: caller.clone(),
            bus: rig.bus.clone(),
            touches: Arc::clone(&rig.touches),
        };
        assert_eq!(
            reopened.call(&ctx, "pad.list", Value::Null).await.unwrap(),
            json!([])
        );
        let EventData::PadChanged(changed) = events.try_recv().unwrap().data else {
            panic!("expected pad.changed");
        };
        assert_eq!(changed.name, "notes");
        let history = rig.touches.history("pad:notes").unwrap();
        assert_eq!(history.len(), 3);
        assert_eq!(history[2].actor, caller);
        assert_eq!(history[2].verb, Verb::Wrote);
        assert_eq!(
            rig.ok(
                &caller,
                "pad.create",
                json!({"name":"notes","text":"explicit new Pad"})
            )
            .await["text"],
            "explicit new Pad"
        );
    }
}

#[tokio::test]
async fn p1_names_that_fold_or_normalize_together_conflict() {
    let rig = Rig::new();
    let a = agent("a");
    for (first, second) in [
        ("notes", "Notes"),
        ("ΑΣ", "ασ"),
        ("straße", "STRASSE"),
        ("caf\u{e9}", "cafe\u{301}"),
        ("\u{1FB4}", "\u{3B1}\u{345}\u{301}"),
    ] {
        rig.ok(&a, "pad.create", json!({"name": first})).await;
        let clash = rig.fail(&a, "pad.create", json!({"name": second})).await;
        assert_eq!(clash.code, code::CONFLICT, "{first} vs {second}");
    }
}

#[tokio::test]
async fn p1_every_method_resolves_other_spellings_to_the_same_pad() {
    let rig = Rig::new();
    let (a, b) = (agent("a"), agent("b"));
    let out = TempDir::new().unwrap();
    rig.ok(&a, "pad.create", json!({"name": "Notes", "text": "x"}))
        .await;

    rig.ok(&a, "pad.write", json!({"name": "nOTES", "text": "y"}))
        .await;
    rig.ok(&b, "pad.append", json!({"name": "NOTES", "text": "z"}))
        .await;
    let read = rig.ok(&a, "pad.read", json!({"name": "notes"})).await;
    assert_eq!(
        (read["name"].as_str(), read["text"].as_str()),
        (Some("Notes"), Some("yz"))
    );
    let path = out.path().join("n.md");
    rig.ok(&b, "pad.export", json!({"name": "NOTES", "path": path}))
        .await;
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "yz");
    rig.ok(&b, "pad.delete", delete("noTES")).await;

    let gone = rig.fail(&a, "pad.read", json!({"name": "Notes"})).await;
    assert_eq!(gone.code, code::NOT_FOUND);
}

#[tokio::test]
async fn p6_a_relative_export_path_is_invalid_params() {
    let rig = Rig::new();
    rig.create("notes", "x").await;

    let err = rig
        .fail(
            &agent("a"),
            "pad.export",
            json!({"name": "notes", "path": "out.md"}),
        )
        .await;

    assert_eq!(err.code, code::INVALID_PARAMS);
}

#[tokio::test]
async fn u148_a_visual_block_survives_export_and_reopening_byte_exact() {
    let dir = TempDir::new().unwrap();
    let a = agent("a");
    let touches = Arc::new(Touches::in_memory().unwrap());
    let call = |pads: Pads, method: &'static str, params: Value| {
        let ctx = Ctx {
            actor: a.clone(),
            bus: Bus::new(),
            touches: Arc::clone(&touches),
        };
        async move { pads.call(&ctx, method, params).await.unwrap() }
    };
    let text = "before\r\n\r\n```mermaid\ngraph TD\n  A --> B  \n```\n\n```excalidraw\n{\"type\":\"excalidraw\",\"version\":2,\"elements\":[]}\n```\n";
    call(
        Pads::open(dir.path(), Bus::new()).unwrap(),
        "pad.create",
        json!({"name": "notes", "text": text}),
    )
    .await;

    let reopened = Pads::open(dir.path(), Bus::new()).unwrap();
    let out = TempDir::new().unwrap();
    let target = out.path().join("notes.md");
    call(
        Pads::open(dir.path(), Bus::new()).unwrap(),
        "pad.export",
        json!({"name": "notes", "path": target}),
    )
    .await;

    assert_eq!(std::fs::read_to_string(&target).unwrap(), text);
    assert_eq!(
        call(reopened, "pad.read", json!({"name": "notes"})).await["text"],
        text
    );
}

#[tokio::test]
async fn u149_a_drawing_survives_export_and_reopening_byte_exact() {
    let dir = TempDir::new().unwrap();
    let a = agent("a");
    let touches = Arc::new(Touches::in_memory().unwrap());
    let call = |pads: Pads, method: &'static str, params: Value| {
        let ctx = Ctx {
            actor: a.clone(),
            bus: Bus::new(),
            touches: Arc::clone(&touches),
        };
        async move { pads.call(&ctx, method, params).await.unwrap() }
    };
    let text = "before\r\n\r\n```excalidraw\n{\"type\":\"excalidraw\",\"version\":2,\"elements\":[{\"type\":\"rectangle\",\"id\":\"a\",\"x\":0,\"y\":0,\"width\":160,\"height\":80,\"label\":{\"text\":\"plan\"}},{\"type\":\"text\",\"id\":\"t\",\"x\":220,\"y\":28,\"text\":\"ship\"},{\"type\":\"arrow\",\"x\":160,\"y\":40,\"width\":60,\"height\":0,\"start\":{\"id\":\"a\"},\"end\":{\"id\":\"t\"}}]}\n```\n";
    call(
        Pads::open(dir.path(), Bus::new()).unwrap(),
        "pad.create",
        json!({"name": "notes", "text": text}),
    )
    .await;

    let reopened = Pads::open(dir.path(), Bus::new()).unwrap();
    let out = TempDir::new().unwrap();
    let target = out.path().join("notes.md");
    call(
        Pads::open(dir.path(), Bus::new()).unwrap(),
        "pad.export",
        json!({"name": "notes", "path": target}),
    )
    .await;

    assert_eq!(std::fs::read_to_string(&target).unwrap(), text);
    assert_eq!(
        call(reopened, "pad.read", json!({"name": "notes"})).await["text"],
        text
    );
}

#[tokio::test]
async fn p16_any_actor_renames_any_pad() {
    for caller in [user(), agent("a"), agent("b")] {
        let rig = Rig::new();
        let original = rig
            .ok(
                &agent("a"),
                "pad.create",
                json!({"name": "notes", "text": "original"}),
            )
            .await;
        rig.ok(
            &user(),
            "pad.move",
            json!({"name": "notes", "home": "home"}),
        )
        .await;
        let mut events = rig.bus.subscribe();
        let renamed = rig.ok(&caller, "pad.rename", json!({"name": "notes", "newName": "plan", "expectedIncarnation": original["incarnation"]})).await;
        assert_eq!(renamed["incarnation"], original["incarnation"]);
        assert_eq!(renamed["revision"], original["revision"]);
        assert_eq!(renamed["text"], "original");
        assert_eq!(renamed["home"], "home");
        assert!(matches!(
            events.try_recv().unwrap().data,
            EventData::PadChanged(_)
        ));
        assert!(matches!(
            events.try_recv().unwrap().data,
            EventData::PadRenamed { .. }
        ));
        let history = rig.touches.history("pad:plan").unwrap();
        assert_eq!(history.last().unwrap().actor, caller);
        assert_eq!(history.last().unwrap().verb, Verb::Wrote);
    }
}
