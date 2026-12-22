#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    dead_code,
    unused_imports
)]
include!("support/panel_host.rs");
use rpc::code;

fn board_panel() -> Value {
    json!({
        "root": "page",
        "elements": {
            "page": {"kind": "stack", "children": ["board"]},
            "board": {"kind": "columns", "drop": {"name": "drop", "args": {"via": "drag"}}, "columns": [
                {"id": "todo", "title": "To do", "cards": ["c1"]},
                {"id": "done", "title": "Done", "cards": []},
            ]},
            "c1": {"kind": "card", "title": "One", "slots": []},
        },
    })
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
async fn ep33_a_drop_action_is_shown() {
    let fx = Fx::start().await;
    fx.show(&board_panel()).await;
    let read = fx
        .plain()
        .await
        .request("panel.read", json!({"dir": "hum"}))
        .await
        .unwrap();
    assert_eq!(read["panel"], board_panel());
}

#[tokio::test]
async fn ep33_a_drop_click_carries_card_and_column_once_for_the_current_render() {
    let fx = Fx::start().await;
    let first = fx.render(&board_panel()).await;
    let second = fx.render(&board_panel()).await;
    let drop = json!({"card": "c1", "column": "done"});
    let stale = press(&fx, first, "board", drop.clone()).await.unwrap_err();
    assert!(message(&stale).starts_with("stale"), "{stale}");
    press(&fx, second, "board", drop.clone()).await.unwrap();
    let again = press(&fx, second, "board", drop).await.unwrap_err();
    assert!(message(&again).starts_with("used"), "{again}");
    let click = fx.until_lines("clicks.log", 1).await.remove(0);
    assert_eq!(click["action"], "drop");
    assert_eq!(
        click["args"],
        json!({"via": "drag", "card": "c1", "column": "done"})
    );
    assert_eq!(click["element"], "board");
}

#[tokio::test]
async fn ep33_a_drop_naming_no_card_or_column_is_invalid() {
    let fx = Fx::start().await;
    let render = fx.render(&board_panel()).await;
    for inputs in [
        json!({}),
        json!({"card": "c1"}),
        json!({"card": "nope", "column": "done"}),
        json!({"card": "c1", "column": "nope"}),
    ] {
        let error = press(&fx, render, "board", inputs).await.unwrap_err();
        assert_eq!(error.code, code::INVALID_PARAMS, "{error}");
    }
}

#[tokio::test]
async fn ep33_a_bad_drop_is_refused() {
    let fx = Fx::start().await;
    let mut panel = board_panel();
    panel["elements"]["board"]["drop"]["name"] = json!("");
    let shown = fx.show(&panel).await;
    assert!(shown["render"].is_null(), "{shown}");
    assert!(
        shown["refused"]["cause"]
            .as_str()
            .unwrap()
            .contains("board")
    );
}

#[tokio::test]
async fn ep33_a_columns_without_a_drop_is_never_pressed() {
    let fx = Fx::start().await;
    let mut panel = board_panel();
    panel["elements"]["board"]
        .as_object_mut()
        .unwrap()
        .remove("drop");
    let render = fx.render(&panel).await;
    let error = press(
        &fx,
        render,
        "board",
        json!({"card": "c1", "column": "done"}),
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, code::INVALID_PARAMS, "{error}");
}

#[tokio::test]
async fn ep33_earlier_components_are_unchanged() {
    let fx = Fx::start().await;
    let render = fx.render(&panel()).await;
    fx.click(&fx.app().await, render).await.unwrap();
    let click = fx.until_lines("clicks.log", 1).await.remove(0);
    assert_eq!(click["action"], "do.it");
}
