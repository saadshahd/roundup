use std::sync::{Arc, Mutex};

use native::gpu_surface::SurfaceInputEvent;
use serde_json::{Value, json};
use tauri::{Listener, Manager};

use super::events::EVENT_INPUT;
use super::input::dispatch_surface_input;
use super::state::GpuTerminalState;
use super::tests::{invoke, test_window};
use crate::Unpoisoned;

#[test]
fn u418_a_gpu_pasted_image_pastes_its_saved_path() {
    let (_app, window) = test_window();
    assert_eq!(
        invoke(
            &window,
            "gpu_terminal_attach",
            json!({
                "terminalId": "p1",
                "rect": { "x": 0.0, "y": 0.0, "width": 800.0, "height": 500.0 },
                "dpr": 2.0
            })
        ),
        Ok(Value::Null)
    );
    let inputs: Arc<Mutex<Vec<Vec<u8>>>> = Arc::new(Mutex::new(Vec::new()));
    {
        let sink = Arc::clone(&inputs);
        window.listen(EVENT_INPUT, move |ev| {
            if let Ok(v) = serde_json::from_str::<Value>(ev.payload())
                && let Ok(bytes) = serde_json::from_value::<Vec<u8>>(v["bytes"].clone())
            {
                sink.lock().unpoisoned().push(bytes);
            }
        });
    }
    let png = b"\x89PNG\r\n\x1a\nu418".to_vec();
    let state = window.state::<GpuTerminalState>();
    dispatch_surface_input(
        &window,
        state.manager(),
        state.renders(),
        state.scrolls(),
        "p1",
        SurfaceInputEvent::PasteImage { png: png.clone() },
    );

    let inputs = inputs.lock().unpoisoned();
    assert_eq!(inputs.len(), 1, "one paste per ⌘V, got {inputs:?}");
    let text = String::from_utf8_lossy(&inputs[0]).into_owned();
    let quoted = text
        .trim_start_matches("\x1b[200~")
        .trim_end_matches("\x1b[201~");
    let path = quoted
        .strip_prefix('\'')
        .and_then(|rest| rest.strip_suffix("' "))
        .unwrap_or_else(|| panic!("expected a quoted path and one space, got {quoted:?}"));
    let saved = std::fs::read(path);
    let _ = std::fs::remove_file(path);
    assert!(
        path.contains("/roundup-pasted/pasted-") && path.ends_with(".png"),
        "expected U418's cache file, got {path}"
    );
    assert_eq!(saved.ok(), Some(png));
}
