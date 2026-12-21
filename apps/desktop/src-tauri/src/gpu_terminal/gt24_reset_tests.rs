use serde_json::{Value, json};
use tauri::Manager;

use super::state::GpuTerminalState;
use super::tests::{invoke, test_window};

/// GT24 (`scenarios/gpu-terminal.md`): a reset keeps the last frame until the snapshot write lands.
#[test]
fn gt24_a_reset_draws_no_blank_frame_before_the_snapshot_lands() {
    let (_app, window) = test_window();
    let state = window.state::<GpuTerminalState>();
    let live = json!({ "x": 40.0, "y": 38.0, "width": 800.0, "height": 500.0 });
    let glyphs = || {
        state
            .manager()
            .get("r1")
            .map(|h| h.session().frame_stats().glyph_instances)
    };

    assert_eq!(
        invoke(
            &window,
            "gpu_terminal_attach",
            json!({ "terminalId": "r1", "rect": live, "dpr": 2.0 })
        ),
        Ok(Value::Null)
    );
    assert_eq!(
        invoke(
            &window,
            "gpu_terminal_write",
            json!({ "terminalId": "r1", "bytes": b"before reset\r\n" })
        ),
        Ok(Value::Null)
    );
    let shown = glyphs();
    assert!(shown.is_some_and(|n| n > 0));

    assert_eq!(
        invoke(&window, "gpu_terminal_reset", json!({ "terminalId": "r1" })),
        Ok(Value::Null)
    );
    assert_eq!(glyphs(), shown);
    assert_eq!(
        invoke(
            &window,
            "gpu_terminal_resize",
            json!({ "terminalId": "r1", "cols": 90, "rows": 20 })
        ),
        Ok(Value::Null)
    );
    assert_eq!(glyphs(), shown);

    assert_eq!(
        invoke(
            &window,
            "gpu_terminal_write",
            json!({ "terminalId": "r1", "bytes": b"snapshot\r\n" })
        ),
        Ok(Value::Null)
    );
    let serialized = invoke(
        &window,
        "gpu_terminal_serialize",
        json!({ "terminalId": "r1" }),
    );
    assert!(
        serialized
            .ok()
            .and_then(|v| v["data"].as_str().map(str::to_owned))
            .is_some_and(|s| s.contains("snapshot") && !s.contains("before reset"))
    );
    assert!(glyphs().is_some_and(|n| n > 0));
}
