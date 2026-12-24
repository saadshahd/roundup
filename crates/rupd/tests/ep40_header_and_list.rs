#![allow(dead_code, unused_imports)]

include!("support/panel_host.rs");

fn list_panel() -> Value {
    json!({
        "root": "page",
        "elements": {
            "page": {"kind": "stack", "children": ["head", "list", "keys"]},
            "head": {"kind": "header", "mark": "Q", "title": "Queue", "count": 1, "note": "ends today", "start": ["view"], "end": ["again"]},
            "view": {"kind": "segments", "label": "View", "value": "view-list", "key": "F", "segments": [
                {"id": "view-list", "label": "List", "key": "L", "action": {"name": "view", "args": {"view": "list"}}},
                {"id": "view-board", "label": "Board", "key": "B", "action": {"name": "view", "args": {"view": "board"}}},
            ]},
            "again": {"kind": "button", "label": "Refresh", "icon": "refresh-cw", "key": "R", "action": {"name": "again", "args": {}}},
            "list": {"kind": "list", "label": "Items", "children": ["r1"]},
            "r1": {"kind": "list-row", "title": "One", "lead": "Q-1",
                "slots": [{"text": "3", "look": {"kind": "pill"}}, {"text": "", "look": {"kind": "person", "own": false}}, {"text": "working", "look": {"kind": "dot", "tone": "pass"}}],
                "tick": {"on": false, "action": {"name": "tick", "args": {"item": "Q-1"}}},
                "peek": {"lead": "Q-1", "facts": [{"label": "Points", "value": "3"}]},
                "menu": [{"kind": "action", "id": "r1.go", "label": "Go", "mark": {"kind": "icon", "icon": "play"}, "note": "now", "key": "Enter", "action": {"name": "go", "args": {}}}]},
            "keys": {"kind": "key-hints", "hints": [{"keys": ["B", "L"], "label": "board / list"}]},
        },
    })
}

async fn refused_with(fx: &Fx, panel: &Value, word: &str) {
    let shown = fx.show(panel).await;
    assert!(shown["render"].is_null(), "{shown}");
    let cause = shown["refused"]["cause"].as_str().unwrap();
    assert!(cause.contains(word), "{cause}");
}

async fn press(fx: &Fx, element: &str) -> Value {
    let render = fx.render(&list_panel()).await;
    fx.app()
        .await
        .request(
            "panel.click",
            json!({"render": render.to_string(), "element": element}),
        )
        .await
        .unwrap();
    fx.until_lines("clicks.log", 1).await.remove(0)
}

#[tokio::test]
async fn ep40_a_header_and_its_switch_are_shown_and_pressed() {
    let fx = Fx::start().await;
    let click = press(&fx, "view-board").await;
    assert_eq!(click["action"], "view");
    assert_eq!(click["args"], json!({"view": "board"}));
}

#[tokio::test]
async fn ep42_a_tick_sends_the_rows_action() {
    let fx = Fx::start().await;
    let click = press(&fx, "r1").await;
    assert_eq!(click["action"], "tick");
    assert_eq!(click["args"], json!({"item": "Q-1"}));
}

#[tokio::test]
async fn ep40_ep42_ep43_a_bad_part_is_refused() {
    let fx = Fx::start().await;
    for (at, value, word) in [
        ("/head/start/0", json!("keys"), "head"),
        ("/view/value", json!("none"), "view"),
        ("/view/segments/1/id", json!("view-list"), "unique"),
        ("/view/segments/1/id", json!("list"), "list"),
        ("/view/segments/0/key", json!("B"), "twice"),
        ("/again/key", json!("X"), "X"),
        ("/again/key", json!("r"), "`r`"),
        ("/list/children/0", json!("again"), "list"),
        ("/r1/title", json!(""), "r1"),
        ("/r1/menu/0/key", json!("M"), "r1.go"),
        ("/r1/peek/facts/0/label", json!(""), "r1"),
        ("/r1/tick/action/name", json!(""), "r1"),
        ("/keys/hints/0/keys", json!([]), "keys"),
    ] {
        let mut panel = list_panel();
        *panel["elements"].pointer_mut(at).unwrap() = value;
        refused_with(&fx, &panel, word).await;
    }
}
