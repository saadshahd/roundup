use std::sync::{Arc, Mutex};

use serde_json::{Value, json};
use tauri::Listener;

use super::events::EVENT_FRAME;
use super::tests::{invoke, test_window, write};
use crate::Unpoisoned;

#[test]
fn gt10_only_a_drawn_frame_names_the_writes_it_holds() {
    let (_app, window) = test_window();
    let frames: Arc<Mutex<Vec<Value>>> = Arc::new(Mutex::new(Vec::new()));
    {
        let sink = Arc::clone(&frames);
        window.listen(EVENT_FRAME, move |event| {
            sink.lock()
                .unpoisoned()
                .push(serde_json::from_str(event.payload()).unwrap_or_default());
        });
    }
    let rect = json!({ "x": 0.0, "y": 0.0, "width": 800.0, "height": 500.0 });
    assert_eq!(
        invoke(
            &window,
            "gpu_terminal_attach",
            json!({ "terminalId": "clock", "rect": rect, "dpr": 2.0 })
        ),
        Ok(Value::Null)
    );
    for writes in 1..=2 {
        frames.lock().unpoisoned().clear();
        assert_eq!(write(&window, "clock", b"a"), Ok(Value::Null));
        let named: Vec<Value> = frames
            .lock()
            .unpoisoned()
            .iter()
            .map(|frame| frame["drawnWrites"].clone())
            .collect();
        assert_eq!(named, [Value::Null, json!(writes)]);
    }
}
