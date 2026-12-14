use serde_json::{Value, json};

pub(super) fn mark(request: &mut Value) {
    if let Some(env) = request.get_mut("env").and_then(Value::as_object_mut) {
        env.insert("TERM_PROGRAM".into(), json!("ghostty"));
        env.insert("TERM_PROGRAM_VERSION".into(), json!("(roundup)"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dc9841b_terminal_run_names_ghostty_marked_roundup_with_no_probe() {
        let mut request = json!({"env": {"TERM_PROGRAM": "iTerm", "TERM_PROGRAM_VERSION": "9"}});
        mark(&mut request);
        assert_eq!(request["env"]["TERM_PROGRAM"], "ghostty");
        assert_eq!(request["env"]["TERM_PROGRAM_VERSION"], "(roundup)");
    }
}
