#![allow(dead_code, unused_imports)]

include!("support/panel_host.rs");

fn panel_with(off: bool) -> Value {
    json!({
        "root": "page",
        "elements": {
            "page": {"kind": "stack", "children": ["btn", "view", "go"]},
            "btn": {"kind": "button", "label": "Refresh", "off": off, "action": {"name": "again", "args": {}}},
            "view": {"kind": "segments", "label": "View", "value": "a", "off": off, "segments": [
                {"id": "a", "label": "A", "action": {"name": "view", "args": {"view": "a"}}},
                {"id": "b", "label": "B", "action": {"name": "view", "args": {"view": "b"}}},
            ]},
            "go": {"kind": "button", "label": "Go", "action": {"name": "go", "args": {}}},
        },
    })
}

async fn click(fx: &Fx, render: u64, element: &str) -> Result<Value, RpcError> {
    fx.app()
        .await
        .request(
            "panel.click",
            json!({"render": render.to_string(), "element": element}),
        )
        .await
}

async fn refused(element: &str) {
    let fx = Fx::start().await;
    let render = fx.render(&panel_with(true)).await;
    let error = click(&fx, render, element).await.unwrap_err();
    assert_eq!(error.code, rpc::code::INVALID_PARAMS, "{error}");
    let text = error.to_string();
    assert!(text.contains(element) && text.contains("off"), "{text}");
    assert!(fx.lines("clicks.log").is_empty());
    click(&fx, render, "go").await.unwrap();
    assert_eq!(fx.until_lines("clicks.log", 1).await.len(), 1);
}

#[tokio::test]
async fn ep46_a_click_on_an_off_button_is_refused_and_writes_no_frame() {
    refused("btn").await;
}

#[tokio::test]
async fn ep46_a_click_on_an_off_segments_is_refused_and_writes_no_frame() {
    refused("b").await;
}

#[tokio::test]
async fn ep46_a_refused_off_click_leaves_the_render_unspent() {
    refused("btn").await;
}

#[tokio::test]
async fn ep46_a_control_that_is_not_off_is_still_pressed() {
    let fx = Fx::start().await;
    let render = fx.render(&panel_with(false)).await;
    click(&fx, render, "btn").await.unwrap();
    assert_eq!(fx.until_lines("clicks.log", 1).await[0]["action"], "again");
}
