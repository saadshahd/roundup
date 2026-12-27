use std::fmt::Write as _;

use serde_json::{Value, json};

use super::tests::{invoke, test_window, write};

#[test]
fn gt60_only_a_hidden_terminal_is_compressed_and_it_reports_the_bytes_it_holds() {
    let (_app, window) = test_window();
    let live = json!({ "x": 0.0, "y": 0.0, "width": 800.0, "height": 500.0 });
    let bytes = || {
        invoke(
            &window,
            "gpu_terminal_compact",
            json!({ "terminalId": "c1" }),
        )
        .ok()
        .and_then(|bytes| bytes.as_u64())
    };
    assert_eq!(
        invoke(
            &window,
            "gpu_terminal_attach",
            json!({ "terminalId": "c1", "rect": live, "dpr": 2.0 })
        ),
        Ok(Value::Null)
    );
    let output = (0..9_000).fold(String::new(), |mut output, line| {
        let _ = write!(output, "line {line:06}\r\n");
        output
    });
    assert_eq!(write(&window, "c1", output.as_bytes()), Ok(Value::Null));

    let shown = bytes();
    assert_eq!(bytes(), shown);
    let hide = json!({ "terminalId": "c1", "rect": live, "dpr": 2.0, "visible": false });
    assert!(invoke(&window, "gpu_terminal_set_rect", hide).is_ok());

    assert!(
        bytes()
            .zip(shown)
            .is_some_and(|(hidden, shown)| hidden > 0 && hidden < shown)
    );
}
