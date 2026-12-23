use serde_json::json;
use tauri::{Manager, WebviewWindow};

use super::state::GpuTerminalState;
use super::tests::{invoke, test_window};

#[test]
fn fp11555e_a_hidden_gpu_terminal_holds_no_drawable_and_keeps_its_session() {
    let (_app, window) = test_window();
    let state = window.state::<GpuTerminalState>();
    let live = json!({ "x": 40.0, "y": 38.0, "width": 800.0, "height": 500.0 });
    let zero = json!({ "x": 0.0, "y": 0.0, "width": 0.0, "height": 0.0 });
    let screen = |window: &WebviewWindow<tauri::test::MockRuntime>| {
        invoke(
            window,
            "gpu_terminal_serialize",
            json!({ "terminalId": "fp" }),
        )
    };
    let live_px = || {
        state
            .manager()
            .get("fp")
            .map(|handle| handle.drawing().live_target_px())
    };

    assert!(
        invoke(
            &window,
            "gpu_terminal_attach",
            json!({ "terminalId": "fp", "rect": live, "dpr": 2.0 })
        )
        .is_ok()
    );
    assert!(
        invoke(
            &window,
            "gpu_terminal_write",
            json!({ "terminalId": "fp", "bytes": b"kept output\r\n" })
        )
        .is_ok()
    );
    let drew = state
        .manager()
        .get("fp")
        .map(|handle| handle.drawing().render_rgba().is_ok());
    assert_eq!(drew, Some(true));
    assert!(live_px().is_some_and(|px| px > 0));
    let before = screen(&window);

    for hide_rect in [live.clone(), zero] {
        assert!(
            invoke(
                &window,
                "gpu_terminal_set_rect",
                json!({ "terminalId": "fp", "rect": hide_rect, "dpr": 2.0, "visible": false })
            )
            .is_ok()
        );
        assert_eq!(live_px(), Some(0));
        assert_eq!(screen(&window), before);
    }

    assert!(
        invoke(
            &window,
            "gpu_terminal_set_rect",
            json!({ "terminalId": "fp", "rect": live, "dpr": 2.0, "visible": true })
        )
        .is_ok()
    );
    assert_eq!(screen(&window), before);
    let redrew = state
        .manager()
        .get("fp")
        .map(|handle| handle.drawing().render_rgba().is_ok());
    assert_eq!(redrew, Some(true));
    assert!(live_px().is_some_and(|px| px > 0));
}
