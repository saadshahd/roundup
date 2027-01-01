use super::*;

async fn message(rig: &Rig, method: &str, params: serde_json::Value) -> String {
    let err = rig.fail(&Actor::user(), method, params).await;
    assert_eq!(err.code, code::NOT_FOUND);
    err.message
}

const ONLY: &str = "; this Project only; to read a Pad of another Project use link_read (rup link read) with its roundup://pad/<name>?project=<key> link";

#[tokio::test]
async fn pa40_an_empty_project_says_this_project_only_and_names_link_read() {
    let rig = Rig::new();
    for method in ["pad.read", "pad.keep"] {
        let text = message(&rig, method, json!({"name": "ghost"})).await;
        assert_eq!(text, format!("not found: pad ghost; no Pads exist{ONLY}"));
    }
}

#[tokio::test]
async fn pa40_a_listed_project_says_this_project_only_and_names_link_read() {
    let rig = Rig::new();
    seven(&rig).await;
    let text = message(&rig, "pad.read", json!({"name": "ghost"})).await;
    assert!(
        text.ends_with(&format!("and 2 more; pad.list shows all{ONLY}")),
        "{text}"
    );
    let near = Rig::new();
    near.create("notes", "x").await;
    let text = message(&near, "pad.read", json!({"name": "notez"})).await;
    assert_eq!(
        text,
        format!("not found: pad notez; nearest is notes{ONLY}")
    );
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
    assert!(
        text.ends_with(&format!("and 2 more; pad.list shows all{ONLY}")),
        "{text}"
    );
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

async fn remove(rig: &Rig, name: &str, operation: &str) {
    rig.ok(
        &Actor::user(),
        "pad.delete",
        json!({"name": name, "operation": operation}),
    )
    .await;
}

#[tokio::test]
async fn pa36_a_missing_pad_that_is_archived_names_its_restore_operation() {
    let rig = Rig::new();
    rig.create("notes", "x").await;
    rig.create("Slow Test Audit", "y").await;
    remove(&rig, "Slow Test Audit", "op-first").await;
    for (method, params) in [
        ("pad.read", json!({"name": "slow test audit"})),
        ("pad.write", json!({"name": "Slow Test Audit", "text": "z"})),
        ("pad.keep", json!({"name": "Slow Test Audit"})),
    ] {
        let text = message(&rig, method, params).await;
        assert!(
            text.ends_with(
                "; Pad Slow Test Audit is archived; restore it with pad.restore {operation: op-first}; this Project only; to read a Pad of another Project use link_read (rup link read) with its roundup://pad/<name>?project=<key> link"
            ),
            "{method}: {text}"
        );
        assert!(
            !text.contains("Pads:") && !text.contains("nearest is"),
            "{text}"
        );
    }
}

#[tokio::test]
async fn pa36_a_live_pad_wins_over_an_archived_one_and_a_stranger_keeps_pa28() {
    let rig = Rig::new();
    rig.create("notes", "x").await;
    rig.create("plan", "y").await;
    remove(&rig, "plan", "op-plan").await;
    rig.create("plan", "again").await;
    let read = rig
        .ok(&Actor::user(), "pad.read", json!({"name": "plan"}))
        .await;
    assert_eq!(read["text"], "again");
    let stranger = message(&rig, "pad.read", json!({"name": "zebra-crossing"})).await;
    assert_eq!(
        stranger,
        format!("not found: pad zebra-crossing; Pads: notes, plan{ONLY}")
    );
}

#[tokio::test]
async fn pa36_a_restored_pad_reads_and_a_second_deletion_names_the_new_operation() {
    let rig = Rig::new();
    rig.create("Slow Test Audit", "y").await;
    remove(&rig, "Slow Test Audit", "op-one").await;
    let listed = rig.ok(&Actor::user(), "pad.archived", json!(null)).await;
    let project = listed[0]["project"].clone();
    rig.ok(
        &Actor::user(),
        "pad.restore",
        json!({"project": project, "operation": "op-one"}),
    )
    .await;
    let read = rig
        .ok(
            &Actor::user(),
            "pad.read",
            json!({"name": "Slow Test Audit"}),
        )
        .await;
    assert_eq!(read["text"], "y");
    remove(&rig, "Slow Test Audit", "op-two").await;
    let text = message(&rig, "pad.read", json!({"name": "Slow Test Audit"})).await;
    assert!(
        text.ends_with(&format!("pad.restore {{operation: op-two}}{ONLY}")),
        "{text}"
    );
}

#[tokio::test]
async fn pa37_a_name_near_an_archived_pad_names_its_restore_operation() {
    let rig = Rig::new();
    rig.create("notes", "x").await;
    rig.create("Slow Test Audit", "y").await;
    remove(&rig, "Slow Test Audit", "op-first").await;
    rig.create("Slow Test Audit", "again").await;
    remove(&rig, "Slow Test Audit", "op-second").await;
    for (method, params) in [
        ("pad.read", json!({"name": "Slow Test Audt"})),
        ("pad.keep", json!({"name": "slow test audt"})),
    ] {
        let text = message(&rig, method, params).await;
        assert!(
            text.starts_with("not found: pad ") && text.contains("; Pads: notes"),
            "{method}: {text}"
        );
        assert!(
            text.ends_with(
                "; nearest archived is Slow Test Audit; restore it with pad.restore {operation: op-second}; this Project only; to read a Pad of another Project use link_read (rup link read) with its roundup://pad/<name>?project=<key> link"
            ),
            "{method}: {text}"
        );
    }
}

#[tokio::test]
async fn pa37_a_near_live_pad_and_a_near_archived_pad_are_both_named() {
    let rig = Rig::new();
    rig.create("Slow Test Audit", "y").await;
    remove(&rig, "Slow Test Audit", "op-1").await;
    rig.create("Slow Test Audi", "x").await;
    let text = message(&rig, "pad.read", json!({"name": "Slow Test Audt"})).await;
    assert_eq!(
        text,
        format!(
            "not found: pad Slow Test Audt; nearest is Slow Test Audi; nearest archived is Slow Test Audit; restore it with pad.restore {{operation: op-1}}{ONLY}"
        )
    );
}

#[tokio::test]
async fn pa37_a_name_near_no_archived_pad_keeps_pa28() {
    let rig = Rig::new();
    rig.create("notes", "x").await;
    rig.create("Slow Test Audit", "y").await;
    remove(&rig, "Slow Test Audit", "op-1").await;
    let text = message(&rig, "pad.read", json!({"name": "zebra-crossing"})).await;
    assert_eq!(
        text,
        format!("not found: pad zebra-crossing; Pads: notes{ONLY}")
    );
}

async fn pa38_rig() -> Rig {
    let rig = Rig::new();
    for name in [
        "Screenshot To Prototype Flow",
        "10185 Prep: 4 Mac Perf Areas",
        "Audit Raw: moo.md Baseline",
        "plan",
        "notes",
    ] {
        rig.create(name, "x").await;
    }
    rig
}

#[tokio::test]
async fn pa38_a_lone_leader_by_shared_words_is_named() {
    let rig = pa38_rig().await;
    let ghost = "Clarify Flow Prototype";
    for (method, params) in [
        ("pad.read", json!({"name": ghost})),
        ("pad.write", json!({"name": ghost, "text": "y"})),
        ("pad.keep", json!({"name": ghost})),
    ] {
        let text = message(&rig, method, params).await;
        assert!(
            text.starts_with(
                "not found: pad Clarify Flow Prototype; closest by words is Screenshot To Prototype Flow; Pads: Screenshot To Prototype Flow, "
            ),
            "{method}: {text}"
        );
    }
}

#[tokio::test]
async fn pa38_a_tie_or_a_single_shared_word_keeps_pa28() {
    let rig = pa38_rig().await;
    for ghost in ["Prototype Zebra"] {
        let text = message(&rig, "pad.read", json!({"name": ghost})).await;
        assert!(!text.contains("closest by words"), "{text}");
        assert!(text.contains("; Pads: "), "{text}");
    }
    rig.create("Flow Prototype Draft", "x").await;
    let text = message(&rig, "pad.read", json!({"name": "Clarify Flow Prototype"})).await;
    assert!(!text.contains("closest by words"), "{text}");
}

#[tokio::test]
async fn pa38_a_near_name_keeps_nearest_only() {
    let rig = pa38_rig().await;
    let text = message(
        &rig,
        "pad.read",
        json!({"name": "Screenshot To Prototype Flaw"}),
    )
    .await;
    assert!(
        text.contains("nearest is Screenshot To Prototype Flow"),
        "{text}"
    );
    assert!(!text.contains("closest by words"), "{text}");
}

async fn pa39_rig() -> Rig {
    let rig = Rig::new();
    for name in [
        "How Others Find And Show Flows",
        "Hum On Claude Code And agy: Probe Results",
        "Research Scores Log",
        "plan",
        "notes",
    ] {
        rig.create(name, "x").await;
    }
    rig
}

#[tokio::test]
async fn pa39_a_shared_filler_word_does_not_rank_a_pad() {
    let rig = pa39_rig().await;
    let ghost = "README Headline Research And Scores";
    for (method, params) in [
        ("pad.read", json!({"name": ghost})),
        ("pad.write", json!({"name": ghost, "text": "y"})),
        ("pad.keep", json!({"name": ghost})),
    ] {
        let text = message(&rig, method, params).await;
        assert!(
            text.starts_with(
                "not found: pad README Headline Research And Scores; closest by words is Research Scores Log; Pads: Research Scores Log, How Others Find And Show Flows, Hum On Claude Code And agy: Probe Results, notes, plan"
            ),
            "{method}: {text}"
        );
    }
}

#[tokio::test]
async fn pa39_filler_words_never_make_a_closest_by_words_leader() {
    let rig = pa39_rig().await;
    let text = message(&rig, "pad.read", json!({"name": "Zebra On And Show"})).await;
    assert!(!text.contains("closest by words"), "{text}");
    let text = message(&rig, "pad.read", json!({"name": "Zebra And Code On Zed"})).await;
    assert!(!text.contains("closest by words"), "{text}");
}

#[tokio::test]
async fn pa39_a_name_of_only_filler_words_keeps_list_order() {
    let rig = pa39_rig().await;
    let text = message(&rig, "pad.read", json!({"name": "And On The"})).await;
    assert!(!text.contains("closest by words"), "{text}");
    assert!(
        text.ends_with(&format!("; Pads: How Others Find And Show Flows, Hum On Claude Code And agy: Probe Results, notes, plan, Research Scores Log{ONLY}")),
        "{text}"
    );
}
