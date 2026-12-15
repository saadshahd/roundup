//! IPC roundtrip proofs for the frozen `gpu-terminal` commands against the mock runtime.

use serde_json::{Value, json};
use tauri::WebviewWindow;

use super::*;

fn invoke(
    window: &WebviewWindow<tauri::test::MockRuntime>,
    cmd: &str,
    body: Value,
) -> Result<Value, Value> {
    let response = tauri::test::get_ipc_response(
        window,
        tauri::webview::InvokeRequest {
            cmd: format!("plugin:{PLUGIN_NAME}|{cmd}"),
            callback: tauri::ipc::CallbackFn(0),
            error: tauri::ipc::CallbackFn(1),
            url: match "tauri://localhost".parse() {
                Ok(url) => url,
                Err(err) => unreachable!("valid static url: {err}"),
            },
            body: tauri::ipc::InvokeBody::Json(body),
            headers: Default::default(),
            invoke_key: tauri::test::INVOKE_KEY.into(),
        },
    )?;
    match response {
        tauri::ipc::InvokeResponseBody::Json(raw) => Ok(match serde_json::from_str(&raw) {
            Ok(val) => val,
            Err(err) => unreachable!("valid ipc json: {err}"),
        }),
        tauri::ipc::InvokeResponseBody::Raw(_) => Ok(Value::Null),
    }
}

fn test_window() -> (
    tauri::App<tauri::test::MockRuntime>,
    WebviewWindow<tauri::test::MockRuntime>,
) {
    let app = match tauri::test::mock_builder()
        .plugin(plugin())
        .build(crate::context())
    {
        Ok(app) => app,
        Err(err) => unreachable!("mock app build failed: {err}"),
    };
    let window = match tauri::WebviewWindowBuilder::new(&app, "main", tauri::WebviewUrl::default())
        .build()
    {
        Ok(w) => w,
        Err(err) => unreachable!("mock window build failed: {err}"),
    };
    (app, window)
}

#[test]
fn p2_all_fifteen_frozen_gpu_terminal_commands_roundtrip() {
    let (_app, window) = test_window();
    let rect = json!({ "x": 120.0, "y": 40.0, "width": 900.0, "height": 600.0 });
    let rgba = json!({ "r": 24, "g": 26, "b": 30, "a": 255 });
    let theme = json!({
        "fg": { "r": 235, "g": 238, "b": 242, "a": 255 },
        "bg": rgba,
        "cursor": { "r": 92, "g": 199, "b": 181, "a": 255 },
        "selectionBg": { "r": 60, "g": 90, "b": 120, "a": 160 },
        "selectionFg": null,
        "ansi": vec![rgba; 16],
    });

    assert_eq!(
        invoke(
            &window,
            "gpu_terminal_attach",
            json!({ "terminalId": "t1", "rect": rect, "dpr": 2.0 })
        ),
        Ok(Value::Null)
    );
    assert_eq!(
        invoke(
            &window,
            "gpu_terminal_set_rect",
            json!({ "terminalId": "t1", "rect": rect, "dpr": 2.0, "visible": true })
        ),
        Ok(Value::Null)
    );
    assert_eq!(
        invoke(
            &window,
            "gpu_terminal_resize",
            json!({ "terminalId": "t1", "cols": 120, "rows": 40 })
        ),
        Ok(Value::Null)
    );
    assert_eq!(
        invoke(
            &window,
            "gpu_terminal_write",
            json!({ "terminalId": "t1", "bytes": [104, 105] })
        ),
        Ok(Value::Null)
    );
    assert_eq!(
        invoke(
            &window,
            "gpu_terminal_set_theme",
            json!({ "terminalId": "t1", "theme": theme })
        ),
        Ok(Value::Null)
    );
    assert_eq!(
        invoke(
            &window,
            "gpu_terminal_set_font",
            json!({ "terminalId": "t1", "family": "JetBrains Mono", "size": 13.0, "lineHeight": 1.35 })
        ),
        Ok(Value::Null)
    );
    assert_eq!(
        invoke(
            &window,
            "gpu_terminal_focus",
            json!({ "terminalId": "t1", "focused": true })
        ),
        Ok(Value::Null)
    );
    assert_eq!(
        invoke(
            &window,
            "gpu_terminal_scroll",
            json!({ "terminalId": "t1", "deltaLines": 5 })
        ),
        Ok(Value::Null)
    );
    assert_eq!(
        invoke(
            &window,
            "gpu_terminal_scroll_to_bottom",
            json!({ "terminalId": "t1" })
        ),
        Ok(Value::Null)
    );
    assert_eq!(
        invoke(
            &window,
            "gpu_terminal_find",
            json!({ "terminalId": "t1", "query": "hello", "backwards": false })
        ),
        Ok(json!(false))
    );
    assert_eq!(
        invoke(
            &window,
            "gpu_terminal_selection",
            json!({ "terminalId": "t1" })
        ),
        Ok(json!(""))
    );
    assert_eq!(
        invoke(
            &window,
            "gpu_terminal_serialize",
            json!({ "terminalId": "t1" })
        ),
        Ok(json!({ "cols": 120, "rows": 40, "data": "" }))
    );
    assert_eq!(
        invoke(&window, "gpu_terminal_turns", json!({ "terminalId": "t1" })),
        Ok(json!([]))
    );
    assert_eq!(
        invoke(
            &window,
            "gpu_terminal_play_lines",
            json!({ "terminalId": "t1", "printed": ["cargo test"] })
        ),
        Ok(json!([]))
    );
    assert_eq!(
        invoke(
            &window,
            "gpu_terminal_detach",
            json!({ "terminalId": "t1" })
        ),
        Ok(Value::Null)
    );
    assert!(
        invoke(
            &window,
            "gpu_terminal_serialize",
            json!({ "terminalId": "t1" })
        )
        .is_err(),
        "detached surface must reject subsequent calls"
    );
}
