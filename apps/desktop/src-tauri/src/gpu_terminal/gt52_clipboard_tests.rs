use std::sync::{Arc, Mutex};

use super::state::GpuTerminalState;
use crate::Unpoisoned;

#[test]
fn gt52_a_written_terminal_copies_through_the_app() -> Result<(), Box<dyn std::error::Error>> {
    let copied = Arc::new(Mutex::new(Vec::new()));
    let clipboard = Arc::clone(&copied);
    let state = GpuTerminalState::new(Arc::new(move |text| {
        clipboard.lock().unpoisoned().push(text.to_owned());
        true
    }));
    let handle = state
        .ensure_session("t", 1.0)
        .map_err(|error| error.to_string())?;
    handle.session().write(b"\x1b]52;c;YWJj\x07");
    assert_eq!(*copied.lock().unpoisoned(), ["abc"]);
    Ok(())
}
