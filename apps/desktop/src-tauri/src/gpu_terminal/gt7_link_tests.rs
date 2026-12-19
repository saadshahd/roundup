use std::sync::{Arc, Mutex};

use serde_json::{Value, json};
use tauri::{Listener, Manager};

use super::tests::{invoke, test_window};
use super::{events, state};
use crate::Unpoisoned;

fn mouse_payload(
    terminal_id: &str,
    action: &str,
    button: Option<isize>,
    click_count: Option<u32>,
    x: f64,
    y: f64,
) -> Value {
    json!({
        "mouse": {
            "terminalId": terminal_id,
            "action": action,
            "button": button,
            "clickCount": click_count,
            "x": x,
            "y": y,
            "shift": false,
            "control": false,
            "option": false,
            "command": false,
            "deltaX": null,
            "deltaY": null,
            "precise": null
        }
    })
}

#[test]
fn u365_gpu_terminal_mouse_click_drag_cancel_and_hover_events() {
    let (_app, window) = test_window();
    let rect = json!({ "x": 0.0, "y": 0.0, "width": 800.0, "height": 400.0 });

    let links: Arc<Mutex<Vec<Value>>> = Arc::new(Mutex::new(Vec::new()));
    let hovers: Arc<Mutex<Vec<Value>>> = Arc::new(Mutex::new(Vec::new()));
    {
        let sink = Arc::clone(&links);
        window.listen(events::EVENT_LINK, move |ev| {
            if let Ok(v) = serde_json::from_str::<Value>(ev.payload()) {
                sink.lock().unpoisoned().push(v);
            }
        });
    }
    {
        let sink = Arc::clone(&hovers);
        window.listen(events::EVENT_HOVER, move |ev| {
            if let Ok(v) = serde_json::from_str::<Value>(ev.payload()) {
                sink.lock().unpoisoned().push(v);
            }
        });
    }

    assert_eq!(
        invoke(
            &window,
            "gpu_terminal_attach",
            json!({ "terminalId": "l1", "rect": rect, "dpr": 2.0 })
        ),
        Ok(Value::Null)
    );
    assert!(
        invoke(
            &window,
            "gpu_terminal_set_rect",
            json!({ "terminalId": "l1", "rect": rect, "dpr": 2.0, "visible": true })
        )
        .is_ok()
    );
    assert_eq!(
        invoke(
            &window,
            "gpu_terminal_resize",
            json!({ "terminalId": "l1", "cols": 60, "rows": 8 })
        ),
        Ok(Value::Null)
    );
    assert_eq!(
        invoke(
            &window,
            "gpu_terminal_write",
            json!({ "terminalId": "l1", "bytes": b"go https://example.com/a ok".to_vec() })
        ),
        Ok(Value::Null)
    );

    let (cell_w, cell_h) = {
        let gpu_state = window.state::<state::GpuTerminalState>();
        let Some(handle) = gpu_state.manager().get("l1") else {
            unreachable!("session l1 must exist");
        };
        let session = handle.lock().unpoisoned();
        let m = session.cell_metrics();
        let dpr = f64::from(m.dpr).max(1.0);
        (
            f64::from(m.cell_width_px) / dpr,
            f64::from(m.cell_height_px) / dpr,
        )
    };
    let x0 = 6.0 + 6.5 * cell_w;
    let x1 = 6.0 + 14.5 * cell_w;
    let y0 = 3.0 + 0.5 * cell_h;

    assert_eq!(
        invoke(
            &window,
            "gpu_terminal_mouse",
            mouse_payload("l1", "move", Some(-1), Some(0), x0, y0)
        ),
        Ok(Value::Null)
    );
    assert_eq!(
        invoke(
            &window,
            "gpu_terminal_mouse",
            mouse_payload("l1", "leave", None, None, x0, y0)
        ),
        Ok(Value::Null)
    );
    {
        let seen = hovers.lock().unpoisoned();
        assert!(
            seen.iter()
                .any(|ev| ev["terminalId"] == json!("l1") && ev["segments"].is_array()),
            "expected hover segments on link move, got {seen:?}"
        );
        assert!(
            seen.last()
                .is_some_and(|ev| ev["terminalId"] == json!("l1") && ev["segments"].is_null()),
            "expected hover clear on leave, got {seen:?}"
        );
    }

    assert_eq!(
        invoke(
            &window,
            "gpu_terminal_mouse",
            mouse_payload("l1", "down", Some(0), Some(1), x0, y0)
        ),
        Ok(Value::Null)
    );
    assert!(links.lock().unpoisoned().is_empty());
    assert_eq!(
        invoke(
            &window,
            "gpu_terminal_mouse",
            mouse_payload("l1", "move", Some(0), Some(1), x1, y0)
        ),
        Ok(Value::Null)
    );
    assert_eq!(
        invoke(
            &window,
            "gpu_terminal_mouse",
            mouse_payload("l1", "up", Some(0), Some(1), x1, y0)
        ),
        Ok(Value::Null)
    );
    assert!(links.lock().unpoisoned().is_empty());

    assert_eq!(
        invoke(
            &window,
            "gpu_terminal_mouse",
            mouse_payload("l1", "down", Some(0), Some(1), x0, y0)
        ),
        Ok(Value::Null)
    );
    assert_eq!(
        invoke(
            &window,
            "gpu_terminal_mouse",
            mouse_payload("l1", "cancel", None, None, 0.0, 0.0)
        ),
        Ok(Value::Null)
    );
    assert_eq!(
        invoke(
            &window,
            "gpu_terminal_mouse",
            mouse_payload("l1", "up", Some(0), Some(1), x0, y0)
        ),
        Ok(Value::Null)
    );
    assert!(links.lock().unpoisoned().is_empty());

    assert_eq!(
        invoke(
            &window,
            "gpu_terminal_mouse",
            mouse_payload("l1", "down", Some(0), Some(1), x0, y0)
        ),
        Ok(Value::Null)
    );
    assert_eq!(
        invoke(
            &window,
            "gpu_terminal_mouse",
            mouse_payload("l1", "up", Some(0), Some(1), x0, y0)
        ),
        Ok(Value::Null)
    );
    assert_eq!(
        links.lock().unpoisoned().as_slice(),
        &[json!({
            "terminalId": "l1",
            "kind": "url",
            "url": "https://example.com/a"
        })]
    );
}
