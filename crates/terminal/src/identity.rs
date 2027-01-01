use serde_json::{Value, json};

use crate::Error;

const INCARNATION: &str = "roundup.incarnation";

pub(super) fn fresh_incarnation() -> Result<String, Error> {
    let mut nonce = [0u8; 32];
    getrandom::fill(&mut nonce).map_err(Error::internal)?;
    Ok(nonce.iter().map(|byte| format!("{byte:02x}")).collect())
}

pub(super) fn kept_incarnation(terminal: &Value) -> Option<String> {
    let label = terminal.get("labels")?.get(INCARNATION)?.as_str()?;
    Some(label.to_owned())
}

pub(super) fn label_incarnation(request: &mut Value, incarnation: &str) {
    if let Some(request) = request.as_object_mut() {
        let labels = request.entry("labels").or_insert_with(|| json!({}));
        if let Some(labels) = labels.as_object_mut() {
            labels.insert(INCARNATION.into(), json!(incarnation));
        }
    }
}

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
