#![allow(dead_code, unused_imports)]

include!("support/panel_host.rs");

fn todo_panel() -> Value {
    json!({
        "root": "page",
        "elements": {
            "page": {"kind": "stack", "children": ["need", "moving"]},
            "need": {"kind": "fold", "heading": "Needs you", "count": 1, "children": ["row"]},
            "moving": {"kind": "fold", "heading": "5 moving", "count": 5, "children": []},
            "row": {"kind": "wait-row", "icon": "list-checks", "title": "Fix the docs", "mark": "now-yours",
                "sentence": "Waits for your review.", "holder": "You", "age": 1_766_000_000_000_i64, "children": ["facts", "path"]},
            "facts": {"kind": "facts", "rows": [
                {"label": "Holds it", "value": "You", "age": 1_766_000_000_000_i64, "tone": "amber"},
                {"label": "Will it land?", "value": "Likely."},
            ]},
            "path": {"kind": "path", "steps": [
                {"mark": "done", "name": "Asked", "at": {"kind": "time", "at": 1_766_000_000_000_i64}},
                {"mark": "failed", "name": "Build", "note": "Sent back once", "at": {"kind": "agent", "name": "Ada"},
                    "action": {"name": "open", "args": {}, "open": {"agent": "a1"}}},
                {"mark": "now-yours", "name": "Review", "at": {"kind": "you"}, "link": {"text": "#12", "url": "https://github.com/o/r/pull/12"},
                    "action": {"name": "look", "args": {"step": "review"}}},
                {"mark": "next", "name": "Merge", "at": {"kind": "now"}},
                {"mark": "optional", "name": "Docs"},
            ]},
        },
    })
}

#[tokio::test]
async fn hu154_the_daemon_accepts_path_facts_and_fold() {
    let fx = Fx::start().await;
    let shown = fx.show(&todo_panel()).await;
    assert!(shown["refused"].is_null(), "{shown}");
    let panel = fx
        .app()
        .await
        .request("panel.read", json!({"dir": "hum"}))
        .await
        .unwrap();
    assert_eq!(
        panel["panel"]["elements"]["path"]["steps"][2]["mark"],
        "now-yours"
    );
    assert_eq!(panel["panel"]["elements"]["need"]["count"], 1);
    assert_eq!(panel["panel"]["elements"]["row"]["holder"], "You");
}

#[tokio::test]
async fn hu154_a_step_action_runs_once() {
    let fx = Fx::start().await;
    let render = fx.render(&todo_panel()).await;
    let app = fx.app().await;
    app.request(
        "panel.click",
        json!({"render": render.to_string(), "element": "path#2"}),
    )
    .await
    .unwrap();
    let click = fx.until_lines("clicks.log", 1).await.remove(0);
    assert_eq!(click["action"], "look");
    assert_eq!(click["args"], json!({"step": "review"}));
    let again = app
        .request(
            "panel.click",
            json!({"render": render.to_string(), "element": "path#2"}),
        )
        .await;
    assert!(again.is_err());
    let none = app
        .request(
            "panel.click",
            json!({"render": render.to_string(), "element": "path#0"}),
        )
        .await;
    assert!(none.is_err());
}

#[tokio::test]
async fn hu154_a_bad_path_facts_or_fold_is_refused() {
    let fx = Fx::start().await;
    for (at, value, word) in [
        ("/need/children/0", json!("path"), "wait-row"),
        ("/need/heading", json!(""), "need"),
        ("/path/steps/0/name", json!(""), "path"),
        (
            "/path/steps/2/link/url",
            json!("javascript:alert(1)"),
            "http",
        ),
        ("/path/steps/2/action/name", json!(""), "path"),
        ("/path/steps/1/at/name", json!(""), "path"),
        ("/facts/rows/0/label", json!(""), "facts"),
        ("/row/children/1", json!("nowhere"), "nowhere"),
    ] {
        let mut panel = todo_panel();
        *panel["elements"].pointer_mut(at).unwrap() = value;
        let shown = fx.show(&panel).await;
        assert!(shown["render"].is_null(), "{at}: {shown}");
        let cause = shown["refused"]["cause"].as_str().unwrap();
        assert!(cause.contains(word), "{at}: {cause}");
    }
}
