use std::sync::Arc;

use serde_json::{Value, json};
use tauri::Manager;

use super::state::GpuTerminalState;
use super::tests::{invoke, test_window};

#[test]
fn u8892k_a_detached_terminal_holds_no_drawable_or_surface() {
    let (_app, window) = test_window();
    let rect = json!({ "x": 120.0, "y": 40.0, "width": 900.0, "height": 600.0 });
    let state = window.state::<GpuTerminalState>();
    let mut kept = Vec::new();
    for at in 0..4 {
        let id = format!("u8892k{at}");
        let args = json!({ "terminalId": id, "rect": rect, "dpr": 2.0 });
        assert_eq!(
            invoke(&window, "gpu_terminal_attach", args),
            Ok(Value::Null)
        );
        kept.push((
            id.clone(),
            state.manager().get(&id).map(|h| Arc::downgrade(&h)),
        ));
    }
    for (id, weak) in &kept {
        let detach = invoke(&window, "gpu_terminal_detach", json!({ "terminalId": id }));
        assert_eq!(detach, Ok(Value::Null));
        assert!(state.manager().get(id).is_none());
        assert!(
            weak.as_ref().is_some_and(|w| w.upgrade().is_none()),
            "{id} session and its textures outlive detach"
        );
    }
    assert_eq!(state.manager().ids(), Vec::<String>::new());
}
