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
fn gt3a_window_event_handler_resyncs_on_resized_focused_and_scale_factor_changed() {
    let (_app, window) = test_window();
    let state = window.state::<GpuTerminalState>();
    let live = json!({ "x": 40.0, "y": 38.0, "width": 800.0, "height": 500.0 });
    let zero = json!({ "x": 0.0, "y": 0.0, "width": 0.0, "height": 0.0 });

    assert_eq!(
        super::classify_window_event(&tauri::WindowEvent::Resized(tauri::PhysicalSize::new(
            1200, 800
        ))),
        Some((None, false))
    );
    assert_eq!(
        super::classify_window_event(&tauri::WindowEvent::Focused(true)),
        Some((None, true))
    );
    assert_eq!(
        super::classify_window_event(&tauri::WindowEvent::Focused(false)),
        None
    );
    assert_eq!(
        super::classify_window_event(&tauri::WindowEvent::Moved(tauri::PhysicalPosition::new(
            10, 20
        ))),
        None
    );

    assert_eq!(
        invoke(
            &window,
            "gpu_terminal_attach",
            json!({ "terminalId": "vis", "rect": live, "dpr": 8.0 })
        ),
        Ok(Value::Null)
    );
    assert_eq!(
        invoke(
            &window,
            "gpu_terminal_attach",
            json!({ "terminalId": "hid", "rect": zero, "dpr": 2.0 })
        ),
        Ok(Value::Null)
    );
    assert_eq!(
        invoke(
            &window,
            "gpu_terminal_write",
            json!({ "terminalId": "vis", "bytes": b"visible row\r\n" })
        ),
        Ok(Value::Null)
    );
    assert_eq!(
        invoke(
            &window,
            "gpu_terminal_write",
            json!({ "terminalId": "hid", "bytes": b"hidden row\r\n" })
        ),
        Ok(Value::Null)
    );

    let clamped_dpr = state
        .manager()
        .get("vis")
        .map(|h| h.lock().unpoisoned().cell_metrics().dpr);
    assert_eq!(clamped_dpr, Some(4.0));

    let resync_rect = native::gpu_surface::SurfaceRect {
        x: 40.0,
        y: 38.0,
        width: 800.0,
        height: 500.0,
    };
    super::apply_window_resync_metrics(
        &window,
        &state,
        vec![
            (
                "vis".to_owned(),
                native::gpu_surface::SurfaceMetrics {
                    frame: resync_rect,
                    drawable_width: 800.0,
                    drawable_height: 500.0,
                    scale: 1.0,
                    visible: true,
                    focused: false,
                },
            ),
            (
                "hid".to_owned(),
                native::gpu_surface::SurfaceMetrics {
                    frame: resync_rect,
                    drawable_width: 800.0,
                    drawable_height: 500.0,
                    scale: 1.0,
                    visible: false,
                    focused: false,
                },
            ),
        ],
        true,
    );

    let vis_dpr = state
        .manager()
        .get("vis")
        .map(|h| h.lock().unpoisoned().cell_metrics().dpr);
    assert_eq!(vis_dpr, Some(1.0));
    let vis_shaped = state
        .manager()
        .get("vis")
        .map(|h| h.lock().unpoisoned().frame_stats().rows_shaped);
    assert!(vis_shaped.is_some_and(|n| n > 0));

    assert!(state.renders().is_hidden("hid"));
    let hid_shaped = state
        .manager()
        .get("hid")
        .map(|h| h.lock().unpoisoned().frame_stats().rows_shaped);
    assert_eq!(hid_shaped, Some(0));
}
