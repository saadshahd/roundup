#![allow(dead_code, unused_imports)]

include!("support/panel_host.rs");

fn act(name: &str) -> Value {
    json!({"name": name, "args": {"for": "x"}})
}

fn controls() -> Value {
    json!({
        "root": "page",
        "elements": {
            "page": {"kind": "stack", "children": ["pick", "ok", "notes", "bar", "seg", "go", "line", "wait"]},
            "pick": {"kind": "select", "label": "Mode", "name": "mode", "value": "a",
                "options": [{"id": "a", "label": "Auto"}, {"id": "b", "label": "By hand"}], "action": act("mode")},
            "ok": {"kind": "toggle", "label": "Ask first", "name": "ask", "on": false, "action": act("ask")},
            "notes": {"kind": "text-area", "label": "Notes", "name": "notes", "value": "hi", "action": act("notes")},
            "bar": {"kind": "progress", "done": 2, "total": 5, "label": "Steps done"},
            "seg": {"kind": "segments", "label": "View", "value": "", "off": true, "segments": [
                {"id": "s1", "label": "One", "action": act("one")}, {"id": "s2", "label": "Two", "action": act("two")}]},
            "go": {"kind": "button", "label": "Go", "action": act("go"), "off": true, "main": true},
            "line": {"kind": "text", "text": "Waits on #12", "quiet": true, "error": true,
                "link": {"text": "#12", "url": "https://github.com/o/r/issues/12"}},
            "wait": {"kind": "wait-row", "title": "Fix", "second": "Second line", "count": 3, "children": []},
        },
    })
}

async fn refused_with(fx: &Fx, panel: &Value, word: &str) {
    let shown = fx.show(panel).await;
    let cause = shown["refused"]["cause"].as_str().unwrap_or_default();
    assert!(cause.contains(word), "{shown}");
}

#[tokio::test]
async fn hu202_the_daemon_accepts_the_new_elements() {
    let fx = Fx::start().await;
    let shown = fx.show(&controls()).await;
    assert!(shown["refused"].is_null(), "{shown}");
    let panel = fx
        .app()
        .await
        .request("panel.read", json!({"dir": "hum"}))
        .await
        .unwrap();
    assert_eq!(panel["panel"]["elements"]["bar"]["total"], 5);
    assert_eq!(panel["panel"]["elements"]["pick"]["options"][1]["id"], "b");
}

#[tokio::test]
async fn hu202_a_text_area_refuses_past_8000() {
    let fx = Fx::start().await;
    let mut panel = controls();
    panel["elements"]["notes"]["value"] = json!("x".repeat(8001));
    refused_with(&fx, &panel, "too long").await;
    let render = fx.render(&controls()).await;
    let sent = fx
        .app()
        .await
        .request(
            "panel.click",
            json!({"render": render.to_string(), "element": "notes", "inputs": {"notes": "x".repeat(8001)}}),
        )
        .await;
    assert!(sent.is_err());
}

#[tokio::test]
async fn hu202_button_text_and_wait_row_gain_their_fields() {
    let fx = Fx::start().await;
    let mut bad = controls();
    bad["elements"]["line"]["link"]["url"] = json!("javascript:alert(1)");
    refused_with(&fx, &bad, "link").await;
    let mut long = controls();
    long["elements"]["wait"]["second"] = json!("y".repeat(201));
    refused_with(&fx, &long, "second line").await;
    let mut past = controls();
    past["elements"]["bar"]["done"] = json!(6);
    refused_with(&fx, &past, "past its total").await;
}

#[tokio::test]
async fn hu202_a_control_sends_one_click_with_its_value() {
    let fx = Fx::start().await;
    let render = fx.render(&controls()).await;
    let app = fx.app().await;
    app.request(
        "panel.click",
        json!({"render": render.to_string(), "element": "pick", "inputs": {"mode": "b"}}),
    )
    .await
    .unwrap();
    let click = fx.until_lines("clicks.log", 1).await.remove(0);
    assert_eq!(click["action"], "mode");
    assert_eq!(click["inputs"], json!({"mode": "b"}));
    let again = app
        .request(
            "panel.click",
            json!({"render": render.to_string(), "element": "ok", "inputs": {"ask": "true"}}),
        )
        .await;
    assert!(again.is_err());
}

#[tokio::test]
async fn hu202_a_control_refuses_a_value_it_does_not_hold() {
    let fx = Fx::start().await;
    let render = fx.render(&controls()).await;
    let app = fx.app().await;
    for (element, inputs) in [
        ("pick", json!({"mode": "z"})),
        ("ok", json!({"ask": "maybe"})),
        ("notes", json!({})),
    ] {
        let sent = app
            .request(
                "panel.click",
                json!({"render": render.to_string(), "element": element, "inputs": inputs}),
            )
            .await;
        assert!(sent.is_err(), "{element}");
    }
}
