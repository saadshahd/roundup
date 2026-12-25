use super::*;

async fn message(rig: &Rig, method: &str, params: serde_json::Value) -> String {
    let err = rig.fail(&Actor::user(), method, params).await;
    assert_eq!(err.code, code::NOT_FOUND);
    err.message
}

#[tokio::test]
async fn pa26_a_missing_pad_names_the_nearest_existing_one() {
    let rig = Rig::new();
    for name in ["notes", "EDP-923 handoff", "plan"] {
        rig.create(name, "x").await;
    }
    let ghost = "EDP-932 handoff";
    for (method, params) in [
        ("pad.read", json!({"name": ghost})),
        ("pad.write", json!({"name": ghost, "text": "y"})),
        ("pad.append", json!({"name": ghost, "text": "y"})),
        ("pad.move", json!({"name": ghost, "home": "x"})),
        ("pad.delete", json!({"name": ghost, "operation": "op-1"})),
        ("pad.keep", json!({"name": ghost})),
    ] {
        let text = message(&rig, method, params).await;
        assert!(text.contains(ghost), "{method}: {text}");
        assert!(
            text.contains("nearest is EDP-923 handoff"),
            "{method}: {text}"
        );
    }
}

#[tokio::test]
async fn pa26_a_name_near_none_lists_up_to_five_pads() {
    let rig = Rig::new();
    let empty = message(&rig, "pad.read", json!({"name": "zebra"})).await;
    assert!(empty.contains("no Pads exist"), "{empty}");
    for name in ["a1", "a2", "a3", "a4", "a5", "a6", "a7"] {
        rig.create(name, "x").await;
    }
    let listed = message(&rig, "pad.read", json!({"name": "zebra-crossing"})).await;
    assert!(listed.contains("Pads: a1, a2, a3, a4, a5"), "{listed}");
    assert!(!listed.contains("a6"), "{listed}");
    assert!(
        listed.contains("and 2 more; pad.list shows all"),
        "{listed}"
    );
}

async fn seven(rig: &Rig) {
    for name in [
        "10185 Prep: 4 Mac Perf Areas",
        "plan",
        "Audit Raw: DreamInbox Live App on Atlas",
        "Audit Raw: moo.md Baseline",
        "notes",
        "Audit Raw: Quoted Video Step-by-Step",
        "Audit Raw: Mappletons X Thread & Posts",
    ] {
        rig.create(name, "x").await;
    }
}

#[tokio::test]
async fn pa28_a_name_sharing_words_lists_those_pads_first() {
    let rig = Rig::new();
    seven(&rig).await;
    for (method, params) in [
        ("pad.read", json!({"name": "Removal Audit App"})),
        ("pad.keep", json!({"name": "Removal Audit App"})),
    ] {
        let text = message(&rig, method, params).await;
        let at = |n: &str| text.find(n).unwrap_or(usize::MAX);
        let app = at("Audit Raw: DreamInbox Live App on Atlas");
        assert!(app < at("Audit Raw: moo.md Baseline"), "{text}");
        for shared in [
            "Audit Raw: moo.md Baseline",
            "Audit Raw: Quoted Video Step-by-Step",
            "Audit Raw: Mappletons X Thread & Posts",
        ] {
            assert!(at(shared) < at("10185 Prep"), "{text}");
        }
        assert!(!text.contains("nearest is"), "{text}");
    }
}

#[tokio::test]
async fn pa28_a_list_cut_at_five_says_how_many_more_exist() {
    let rig = Rig::new();
    seven(&rig).await;
    let text = message(&rig, "pad.read", json!({"name": "Removal Audit App"})).await;
    assert!(text.ends_with("and 2 more; pad.list shows all"), "{text}");
    let few = Rig::new();
    for name in ["a1", "a2", "a3"] {
        few.create(name, "x").await;
    }
    let text = message(&few, "pad.read", json!({"name": "zebra-crossing"})).await;
    assert!(!text.contains("more;"), "{text}");
}

#[tokio::test]
async fn pa28_a_name_sharing_no_word_keeps_list_order() {
    let rig = Rig::new();
    for name in ["a1", "a2", "a3", "a4", "a5", "a6"] {
        rig.create(name, "x").await;
    }
    let text = message(&rig, "pad.read", json!({"name": "zebra-crossing"})).await;
    assert!(
        text.contains("Pads: a1, a2, a3, a4, a5, and 1 more"),
        "{text}"
    );
}
