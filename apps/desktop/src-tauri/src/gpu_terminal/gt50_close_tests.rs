use serde_json::json;
use tauri::Manager;

use super::state::GpuTerminalState;
use super::tests::{invoke, test_window};

#[test]
fn gt50_closing_a_gpu_terminal_keeps_its_renderer_and_no_drawable() {
    let (_app, window) = test_window();
    let state = window.state::<GpuTerminalState>();
    let live = json!({ "x": 40.0, "y": 38.0, "width": 800.0, "height": 500.0 });
    assert!(
        invoke(
            &window,
            "gpu_terminal_attach",
            json!({ "terminalId": "closed", "rect": live, "dpr": 2.0 })
        )
        .is_ok()
    );
    let held = state.manager().get("closed");
    let held = held.as_deref();
    assert_eq!(
        held.map(|handle| handle.drawing().render_rgba().is_ok()),
        Some(true)
    );
    let viewport = held.map(|handle| handle.session().viewport_px());

    assert!(
        invoke(
            &window,
            "gpu_terminal_detach",
            json!({ "terminalId": "closed" })
        )
        .is_ok()
    );

    assert_eq!(
        held.map(|handle| handle.drawing().live_target_px()),
        Some(0)
    );
    assert_eq!(held.map(|handle| handle.session().viewport_px()), viewport);
}
