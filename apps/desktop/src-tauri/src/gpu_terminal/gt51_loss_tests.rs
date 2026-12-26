use serde_json::json;
use tauri::{Listener, Manager};

use super::events::EVENT_LOST;
use super::state::GpuTerminalState;
use super::tests::{invoke, test_window, write};

#[test]
fn gt51_a_hidden_terminal_rebuilds_when_shown_and_a_loss_that_keeps_returning_is_told() {
    let (_app, window) = test_window();
    let state = window.state::<GpuTerminalState>();
    let (told, heard) = std::sync::mpsc::channel();
    window.listen(EVENT_LOST, move |event| {
        let _ = told.send(event.payload().to_owned());
    });
    let zero = json!({ "x": 0.0, "y": 0.0, "width": 0.0, "height": 0.0 });
    let live = json!({ "x": 40.0, "y": 38.0, "width": 800.0, "height": 500.0 });
    let show = |rect: &serde_json::Value| {
        invoke(
            &window,
            "gpu_terminal_set_rect",
            json!({ "terminalId": "lost", "rect": rect, "dpr": 2.0, "visible": true }),
        )
    };
    let attach = json!({ "terminalId": "lost", "rect": live, "dpr": 2.0 });
    assert!(invoke(&window, "gpu_terminal_attach", attach).is_ok());
    let handle = state.manager().get("lost");
    let handle = handle.as_deref();
    let lose = || {
        if let Some(handle) = handle {
            handle.drawing().force_device_loss();
        }
    };

    assert!(show(&zero).is_ok());
    lose();
    assert!(write(&window, "lost", b"while hidden").is_ok());
    assert_eq!(
        handle.map(|handle| handle.drawing().live_target_px()),
        Some(0)
    );

    assert!(show(&live).is_ok());
    assert_eq!(
        handle.map(|handle| handle.drawing().render_rgba().is_ok()),
        Some(true)
    );

    for _ in 0..3 {
        lose();
        assert!(write(&window, "lost", b".").is_ok());
    }
    assert_eq!(
        heard.try_recv().ok(),
        Some(json!({ "terminalId": "lost" }).to_string())
    );
    assert!(state.renders().is_hidden("lost"));
}
