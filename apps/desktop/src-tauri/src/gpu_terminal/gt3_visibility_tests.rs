use serde_json::{Value, json};
use tauri::Manager;

use super::state::GpuTerminalState;
use super::tests::{invoke, test_window};
use crate::Unpoisoned;

#[test]
fn gt3_hidden_and_zero_rect_skip_frames_until_visible() {
    let (_app, window) = test_window();
    let state = window.state::<GpuTerminalState>();
    let zero = json!({ "x": 0.0, "y": 0.0, "width": 0.0, "height": 0.0 });
    let live = json!({ "x": 40.0, "y": 38.0, "width": 800.0, "height": 500.0 });

    assert_eq!(
        invoke(
            &window,
            "gpu_terminal_attach",
            json!({ "terminalId": "h1", "rect": zero, "dpr": 2.0 })
        ),
        Ok(Value::Null)
    );
    assert!(state.renders().is_hidden("h1"));
    assert_eq!(
        invoke(
            &window,
            "gpu_terminal_write",
            json!({ "terminalId": "h1", "bytes": b"hidden output\r\n" })
        ),
        Ok(Value::Null)
    );

    let stats_while_zero = state
        .manager()
        .get("h1")
        .map(|h| h.lock().unpoisoned().frame_stats());
    assert_eq!(stats_while_zero.map(|s| s.rows_shaped), Some(0));

    assert!(
        invoke(
            &window,
            "gpu_terminal_set_rect",
            json!({ "terminalId": "h1", "rect": live, "dpr": 2.0, "visible": true })
        )
        .is_ok()
    );
    assert!(!state.renders().is_hidden("h1"));
    let stats_visible = state
        .manager()
        .get("h1")
        .map(|h| h.lock().unpoisoned().frame_stats());
    assert!(stats_visible.is_some_and(|s| s.rows_shaped > 0));

    assert!(
        invoke(
            &window,
            "gpu_terminal_set_rect",
            json!({ "terminalId": "h1", "rect": zero, "dpr": 2.0, "visible": true })
        )
        .is_ok()
    );
    assert!(state.renders().is_hidden("h1"));
    assert_eq!(
        invoke(
            &window,
            "gpu_terminal_write",
            json!({ "terminalId": "h1", "bytes": b"while zero\r\n" })
        ),
        Ok(Value::Null)
    );
    let stats_after_zero_write = state
        .manager()
        .get("h1")
        .map(|h| h.lock().unpoisoned().frame_stats());
    assert_eq!(
        stats_after_zero_write.map(|s| (s.rows_shaped, s.bg_instances)),
        stats_visible.map(|s| (s.rows_shaped, s.bg_instances))
    );

    assert!(
        invoke(
            &window,
            "gpu_terminal_set_rect",
            json!({ "terminalId": "h1", "rect": live, "dpr": 2.0, "visible": true })
        )
        .is_ok()
    );
    assert!(!state.renders().is_hidden("h1"));
    let serialized = invoke(
        &window,
        "gpu_terminal_serialize",
        json!({ "terminalId": "h1" }),
    );
    assert!(
        serialized
            .ok()
            .and_then(|v| v["data"].as_str().map(str::to_owned))
            .is_some_and(|s| s.contains("hidden output") && s.contains("while zero"))
    );

    assert_eq!(
        invoke(
            &window,
            "gpu_terminal_detach",
            json!({ "terminalId": "h1" })
        ),
        Ok(Value::Null)
    );
    assert!(!state.renders().is_hidden("h1"));
}

#[test]
fn gt3a_window_resize_reaches_the_host_once_and_other_events_do_not() {
    let (app, _window) = test_window();
    let calls = std::cell::Cell::new(0);
    let resized = tauri::WindowEvent::Resized(tauri::PhysicalSize::new(1200, 800));
    super::on_window_event(app.handle(), "main", &resized, |_| {
        calls.set(calls.get() + 1)
    });
    assert_eq!(calls.get(), 1);
    super::on_window_event(
        app.handle(),
        "main",
        &tauri::WindowEvent::ScaleFactorChanged {
            scale_factor: 2.0,
            new_inner_size: tauri::PhysicalSize::new(2400, 1600),
        },
        |_| calls.set(calls.get() + 1),
    );
    assert_eq!(calls.get(), 2);
    super::on_window_event(
        app.handle(),
        "main",
        &tauri::WindowEvent::Focused(true),
        |_| calls.set(calls.get() + 1),
    );
    super::on_window_event(app.handle(), "other", &resized, |_| {
        calls.set(calls.get() + 1)
    });
    assert_eq!(calls.get(), 2);
}
