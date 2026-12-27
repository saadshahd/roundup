use std::sync::mpsc;

use serde_json::{Value, json};
use tauri::Listener;

use super::events::EVENT_FRAME;
use super::tests::{test_window, write};

#[test]
fn gt54_a_frame_names_application_cursor_keys_while_a_program_holds_them() {
    let (_app, window) = test_window();
    let (sender, frames) = mpsc::channel();
    window.listen(EVENT_FRAME, move |event| {
        let _ = sender.send(event.payload().to_owned());
    });
    let named = |bytes: &[u8]| -> Vec<Value> {
        assert_eq!(write(&window, "keys", bytes), Ok(Value::Null));
        frames
            .try_iter()
            .filter_map(|payload| serde_json::from_str::<Value>(&payload).ok())
            .map(|frame| frame["cursorKeys"].clone())
            .collect()
    };
    assert_eq!(named(b"\x1b[?1h"), [json!(true), json!(true)]);
    assert_eq!(named(b"vim"), [json!(true), json!(true)]);
    assert_eq!(named(b"\x1b[?1l"), [Value::Null, Value::Null]);
}
