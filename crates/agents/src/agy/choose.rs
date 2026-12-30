use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

const DENY: &str = "cat >/dev/null; printf '{\"decision\":\"deny\"}'";

#[derive(Debug)]
pub(crate) enum Failure {
    Setup(String),
    Call(String),
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (Self::Setup(cause) | Self::Call(cause)) = self;
        f.write_str(cause)
    }
}

fn write_denying_hook(dir: &Path) -> Result<(), String> {
    let root = dir.join(".agents");
    let hooks = json!({"roundup": {"PreToolUse": [{
        "matcher": "*",
        "hooks": [{"type": "command", "command": DENY, "timeout": 5}],
    }]}});
    crate::launch_files::replace_file(&root.join("hooks.json"), &hooks)
        .map_err(|e| format!("the denying hook could not be written: {e}"))
}

fn unwrapped<T: DeserializeOwned>(bytes: &[u8]) -> Result<T, String> {
    let mut value: Value =
        serde_json::from_slice(bytes).map_err(|e| format!("output is not JSON: {e}"))?;
    for key in ["structured_output", "result", "response"] {
        let Some(inner) = value.get(key).cloned() else {
            continue;
        };
        value = match inner {
            Value::String(text) => {
                serde_json::from_str(&text).map_err(|e| format!("answer is not JSON: {e}"))?
            }
            other => other,
        };
        break;
    }
    serde_json::from_value(value).map_err(|e| format!("invalid structured output: {e}"))
}

pub(crate) async fn run<T: DeserializeOwned>(
    bin: &std::ffi::OsStr,
    system: &str,
    schema: &str,
    input: &str,
    bound: Duration,
) -> Result<T, Failure> {
    let (tier, effort) = crate::models::default_for(crate::models::Work::Housekeeping);
    let model = super::models::launch_model(tier, Some(effort), false)
        .ok_or_else(|| Failure::Setup("agy's small model is not listed".into()))?;
    let dir = tempfile::Builder::new()
        .prefix("roundup-agy-choose-")
        .tempdir()
        .map_err(|e| Failure::Setup(format!("working folder: {e}")))?;
    write_denying_hook(dir.path()).map_err(Failure::Setup)?;
    let mut command = rpc::busy::async_command(bin);
    command
        .args([
            "--print",
            "--output-format",
            "json",
            "--json-schema",
            schema,
            "--sandbox",
            "--disable-slash-commands",
            "--model",
            &model,
        ])
        .current_dir(dir.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0)
        .kill_on_drop(true);
    let prompt = format!("{system}\n\n{input}");
    let bytes = crate::claude_code::one_shot::drive(command, prompt.as_bytes(), bound)
        .await
        .map_err(Failure::Call)?;
    unwrapped(&bytes).map_err(Failure::Call)
}
