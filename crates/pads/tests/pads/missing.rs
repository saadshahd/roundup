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
}
