#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#[path = "support/rupd_harness.rs"]
include!("support/panel_host.rs");

fn board_panel() -> Value {
    json!({
        "root": "page",
        "elements": {
            "page": {"kind": "stack", "children": ["board", "ship", "name"]},
            "board": {"kind": "columns", "columns": [
                {"id": "todo", "title": "To do", "glyph": "amber", "cards": ["c1", "c2"]},
                {"id": "done", "title": "Done", "cards": []},
            ]},
            "c1": {"kind": "card", "title": "One", "slots": [{"text": "P1"}, {"chip": "tag"}], "menu": [
                {"kind": "action", "id": "c1.move", "label": "Move", "action": {"name": "move", "args": {"to": "done"}}},
                {"kind": "separator"},
                {"kind": "submenu", "label": "More", "items": [
                    {"kind": "action", "id": "c1.close", "label": "Close", "action": {"name": "close", "args": {"secret": "stored"}, "sheet": "confirm"}},
                ]},
            ]},
            "c2": {"kind": "card", "title": "Two", "slots": []},
            "tag": {"kind": "chip", "text": "bug", "tone": "neutral"},
            "ship": {"kind": "button", "label": "Ship", "action": {"name": "ship", "args": {}, "sheet": "confirm"}},
            "name": {"kind": "input", "label": "Comment", "name": "comment", "value": "hello"},
            "confirm": {"kind": "sheet", "title": "Close it?", "fields": ["name"], "send": {"label": "Close", "action": {"name": "close.now", "args": {"secret": "stored"}}}},
        },
    })
}

#[tokio::test]
async fn ep30_columns_and_cards_are_shown() {
    let fx = Fx::start().await;
    let shown = fx.show(&board_panel()).await;
    assert!(shown["render"].is_string(), "{shown}");
    let read = fx
        .plain()
        .await
        .request("panel.read", json!({"dir": "hum"}))
        .await
        .unwrap();
    assert_eq!(read["panel"], board_panel());
}

async fn refused_with(fx: &Fx, panel: &Value, word: &str) {
    let shown = fx.show(panel).await;
    assert!(shown["render"].is_null(), "{shown}");
    let cause = shown["refused"]["cause"].as_str().unwrap();
    assert!(cause.contains(word), "{cause}");
}

#[tokio::test]
async fn ep30_a_bad_card_reference_or_over_the_caps_is_refused() {
    let fx = Fx::start().await;
    let mut panel = board_panel();
    panel["elements"]["board"]["columns"][1]["cards"] = json!(["tag"]);
    refused_with(&fx, &panel, "board").await;
    let mut panel = board_panel();
    panel["elements"]["board"]["columns"][1]["cards"] = json!(["c1"]);
    refused_with(&fx, &panel, "c1").await;
    let mut panel = board_panel();
    panel["elements"]["c1"]["slots"] = json!([{"chip": "board"}]);
    refused_with(&fx, &panel, "c1").await;
    let mut panel = board_panel();
    panel["elements"]["board"]["columns"][1]["id"] = json!("todo");
    refused_with(&fx, &panel, "todo").await;
    let mut panel = board_panel();
    panel["elements"]["board"]["columns"] = json!(
        (0..13)
            .map(|n| json!({"id": format!("k{n}"), "title": "k", "cards": []}))
            .collect::<Vec<_>>()
    );
    refused_with(&fx, &panel, "board").await;
    let mut panel = board_panel();
    let mut cards = Vec::new();
    for n in 0..201 {
        panel["elements"][format!("x{n}")] = json!({"kind": "card", "title": "x", "slots": []});
        cards.push(format!("x{n}"));
    }
    panel["elements"]["board"]["columns"][1]["cards"] = json!(cards);
    refused_with(&fx, &panel, "board").await;
    let mut panel = board_panel();
    panel["elements"]["c2"]["slots"] =
        json!((0..7).map(|_| json!({"text": "s"})).collect::<Vec<_>>());
    refused_with(&fx, &panel, "c2").await;
}

#[tokio::test]
async fn ep30_hello_components_lists_columns_and_card() {
    let fx = Fx::start().await;
    let hello = fx.until_lines("hello.log", 1).await.remove(0);
    let components = hello["components"].as_array().unwrap();
    for kind in ["columns", "card", "sheet"] {
        assert!(components.iter().any(|each| each == kind), "{kind}");
    }
}

#[tokio::test]
async fn ep30_the_first_seven_components_are_unchanged() {
    let fx = Fx::start().await;
    let render = fx.render(&panel()).await;
    fx.click(&fx.app().await, render).await.unwrap();
    let click = fx.until_lines("clicks.log", 1).await.remove(0);
    assert_eq!(click["action"], "do.it");
    assert_eq!(click["args"], json!({"secret": "stored"}));
}

#[tokio::test]
async fn ep31_a_menu_is_shown() {
    let fx = Fx::start().await;
    let mut panel = board_panel();
    panel["elements"]["list"] = json!({"kind": "wait-row", "icon": "clock", "title": "Row", "menu": [
        {"kind": "action", "id": "row.go", "label": "Go", "action": {"name": "go", "args": {}}},
    ]});
    panel["elements"]["page"]["children"] = json!(["list"]);
    let shown = fx.show(&panel).await;
    assert!(shown["render"].is_string(), "{shown}");
}

#[tokio::test]
async fn ep31_a_bad_menu_is_refused() {
    let fx = Fx::start().await;
    let mut panel = board_panel();
    panel["elements"]["c1"]["menu"][0]["label"] = json!("");
    refused_with(&fx, &panel, "c1").await;
    let mut panel = board_panel();
    panel["elements"]["c1"]["menu"][2]["items"][0]["action"]["sheet"] = json!("tag");
    refused_with(&fx, &panel, "c1").await;
    let mut panel = board_panel();
    let mut deep = json!({"kind": "separator"});
    for _ in 0..4 {
        deep = json!({"kind": "submenu", "label": "d", "items": [deep]});
    }
    panel["elements"]["c1"]["menu"] = json!([deep]);
    refused_with(&fx, &panel, "c1").await;
    let mut panel = board_panel();
    panel["elements"]["c1"]["menu"] = json!(
        (0..31)
            .map(|_| json!({"kind": "separator"}))
            .collect::<Vec<_>>()
    );
    refused_with(&fx, &panel, "c1").await;
}

async fn press(fx: &Fx, render: u64, element: &str, inputs: Value) -> Result<Value, RpcError> {
    fx.app()
        .await
        .request(
            "panel.click",
            json!({"render": render.to_string(), "element": element, "inputs": inputs}),
        )
        .await
}

#[tokio::test]
async fn ep31_a_menu_click_passes_once_for_the_current_render_only() {
    let fx = Fx::start().await;
    let first = fx.render(&board_panel()).await;
    let second = fx.render(&board_panel()).await;
    let stale = press(&fx, first, "c1.move", json!({})).await.unwrap_err();
    assert!(message(&stale).starts_with("stale"), "{stale}");
    press(&fx, second, "c1.move", json!({})).await.unwrap();
    let again = press(&fx, second, "c1.move", json!({})).await.unwrap_err();
    assert!(message(&again).starts_with("used"), "{again}");
    let click = fx.until_lines("clicks.log", 1).await.remove(0);
    assert_eq!(click["action"], "move");
    assert_eq!(click["args"], json!({"to": "done"}));
    assert_eq!(click["element"], "c1.move");
}

#[tokio::test]
async fn ep31_a_menu_raises_nothing_outside_its_mode() {
    let fx = Fx::start().await;
    let mut events = fx.plain().await;
    events.request("events.subscribe", json!({})).await.unwrap();
    let shown = fx.show(&board_panel()).await;
    let mut names = Vec::new();
    loop {
        let event = tokio::time::timeout(Duration::from_secs(10), events.next_event())
            .await
            .unwrap()
            .unwrap();
        let event = serde_json::to_value(event).unwrap();
        let name = event["name"].as_str().unwrap().to_owned();
        let last = name == "panel.changed" && event["data"]["render"] == shown["render"];
        names.push(name);
        if last {
            break;
        }
    }
    for name in &names {
        for word in [
            "problem", "toast", "alert", "inbox", "badge", "message", "note",
        ] {
            assert!(!name.contains(word), "{names:?}");
        }
    }
}

#[tokio::test]
async fn ep32_a_sheet_is_shown() {
    let fx = Fx::start().await;
    let shown = fx.show(&board_panel()).await;
    assert!(shown["render"].is_string(), "{shown}");
}

#[tokio::test]
async fn ep32_the_send_click_carries_the_edited_inputs() {
    let fx = Fx::start().await;
    let render = fx.render(&board_panel()).await;
    press(&fx, render, "confirm", json!({"comment": "edited"}))
        .await
        .unwrap();
    let click = fx.until_lines("clicks.log", 1).await.remove(0);
    assert_eq!(click["action"], "close.now");
    assert_eq!(click["args"], json!({"secret": "stored"}));
    assert_eq!(click["inputs"], json!({"comment": "edited"}));
}

#[tokio::test]
async fn ep32_no_click_goes_out_until_send() {
    let fx = Fx::start().await;
    let render = fx.render(&board_panel()).await;
    for element in ["ship", "c1.close"] {
        let refused = press(&fx, render, element, json!({})).await.unwrap_err();
        assert!(message(&refused).contains("sheet"), "{refused}");
    }
    assert!(fx.lines("clicks.log").is_empty());
}

#[tokio::test]
async fn ep32_a_bad_sheet_is_refused() {
    let fx = Fx::start().await;
    let mut panel = board_panel();
    panel["elements"]["confirm"]["fields"] = json!(["tag"]);
    refused_with(&fx, &panel, "confirm").await;
    let mut panel = board_panel();
    panel["elements"]["twin"] = json!({"kind": "input", "label": "Again", "name": "comment"});
    panel["elements"]["confirm"]["fields"] = json!(["name", "twin"]);
    refused_with(&fx, &panel, "comment").await;
    let mut panel = board_panel();
    let mut fields = Vec::new();
    for n in 0..13 {
        panel["elements"][format!("f{n}")] =
            json!({"kind": "input", "label": "f", "name": format!("f{n}")});
        fields.push(format!("f{n}"));
    }
    panel["elements"]["confirm"]["fields"] = json!(fields);
    refused_with(&fx, &panel, "confirm").await;
    let mut panel = board_panel();
    panel["elements"]["ship"]["action"]["sheet"] = json!("name");
    refused_with(&fx, &panel, "ship").await;
}
