//! `rup signal` spools only what a Daemon reads, cut as its reader cuts it, to bound a Spool line.

use serde_json::{Map, Value, json};

use super::status_label::answered;
use super::toolcall::{SUMMARY_MAX, preview};

const SHORT: usize = 64;
const PATH: usize = 400;
const LABEL: usize = 256;
const PROMPT: usize = 1024;
const SUMMARY_FIELDS: [&str; 3] = ["pattern", "query", "url"];
pub const ARGUMENTS: &str = "roundup_arguments";
/// Set before `tool_response` is cut to a preview, which cannot be read for answers.
pub const ANSWERED: &str = "roundup_answered";

pub fn usage_total(usage: &Value) -> Option<u64> {
    let count = |key: &str| usage.get(key).and_then(Value::as_u64);
    count("input_tokens")?
        .checked_add(count("cache_read_input_tokens").unwrap_or(0))?
        .checked_add(count("cache_creation_input_tokens").unwrap_or(0))
}

const PARAM_KEEP_BYTES: usize = 8192;

pub fn params(params: Value) -> Value {
    match params {
        Value::String(text) if text.len() > PARAM_KEEP_BYTES => {
            Value::from(preview(&Value::String(text)))
        }
        Value::Array(items) => Value::Array(items.into_iter().map(self::params).collect()),
        Value::Object(fields) => Value::Object(
            fields
                .into_iter()
                .map(|(key, value)| (key, self::params(value)))
                .collect(),
        ),
        other => other,
    }
}

pub fn payload(payload: &Value) -> Value {
    let Some(source) = payload.as_object() else {
        return Value::Null;
    };
    let mut kept = Map::new();
    let mut keep = |key: &str, value: Option<Value>| {
        if let Some(value) = value {
            kept.insert(key.to_owned(), value);
        }
    };
    let head = |value: &Value, max: usize| {
        value
            .as_str()
            .map(|text| Value::from(text.chars().take(max).collect::<String>()))
    };
    let event = source.get("hook_event_name").and_then(Value::as_str);
    for key in [
        "hook_event_name",
        "tool_name",
        "tool_use_id",
        "agent_id",
        "prompt_id",
        "session_id",
        "source",
        "reason",
        "trigger",
    ] {
        keep(key, source.get(key).and_then(|v| head(v, SHORT)));
    }
    for key in ["message", "mcp_server_name", "compact_summary"] {
        keep(key, source.get(key).and_then(|v| head(v, LABEL)));
    }
    keep(
        "transcript_path",
        source.get("transcript_path").and_then(|v| head(v, PATH)),
    );
    keep("prompt", source.get("prompt").and_then(|v| head(v, PROMPT)));
    keep(
        "last_assistant_message",
        source
            .get("last_assistant_message")
            .and_then(Value::as_str)
            .map(|text| Value::from(crate::stop_judge::model_input(text))),
    );
    keep(
        "duration_ms",
        source.get("duration_ms").filter(|v| v.is_u64()).cloned(),
    );
    keep(
        "usage",
        source
            .get("usage")
            .and_then(usage_total)
            .map(|total| json!({ "input_tokens": total })),
    );
    // The preview of a preview is itself, so the cut line can carry the preview.
    let input = source.get("tool_input").filter(|v| !v.is_null());
    if let Some(input) = input {
        let mut small = Map::new();
        for (key, max) in [
            ("command", LABEL),
            ("file_path", PATH),
            ("notebook_path", PATH),
        ] {
            if let Some(text) = input.get(key).and_then(|v| head(v, max)) {
                small.insert(key.to_owned(), text);
            }
        }
        for key in SUMMARY_FIELDS {
            if let Some(text) = input.get(key).and_then(|v| head(v, SUMMARY_MAX)) {
                small.insert(key.to_owned(), text);
            }
        }
        if let Some(question) = input
            .pointer("/questions/0/question")
            .and_then(|v| head(v, LABEL))
        {
            small.insert("questions".to_owned(), json!([{ "question": question }]));
        }
        keep("tool_input", Some(Value::Object(small)));
        if event == Some("PreToolUse") {
            keep(ARGUMENTS, Some(Value::from(preview(input))));
        }
    }
    let failed = event == Some("PostToolUseFailure");
    let error = source.get("error").filter(|v| v.is_string());
    match event {
        Some("PostToolUse" | "PostToolUseFailure") => {
            let result = match error {
                Some(error) if failed => Some(error),
                _ => source.get("tool_response").filter(|v| !v.is_null()),
            };
            let key = if failed && error.is_some() {
                "error"
            } else {
                "tool_response"
            };
            keep(key, result.map(|v| Value::from(preview(v))));
            keep(ANSWERED, answered(payload).then_some(Value::Bool(true)));
        }
        _ => keep("error", error.and_then(|v| head(v, SHORT))),
    }
    Value::Object(kept)
}

#[cfg(test)]
mod tests {
    use super::super::status_label::hook_status;
    use super::super::toolcall::{fold, written_path};
    use super::*;

    const HUGE: usize = 10 * 1024 * 1024;

    fn applied(payloads: &[&Value]) -> String {
        let mut current = None;
        for payload in payloads {
            fold(&mut current, payload, "/p", 1000);
        }
        let last = payloads.last().expect("a payload");
        let statuses: Vec<_> = payloads.iter().map(|p| hook_status(p)).collect();
        format!("{current:?} {:?} {statuses:?}", written_path(last))
    }

    #[test]
    fn sp8684a_the_cut_line_applies_as_the_whole_payload() {
        for fill in ["x", "é", "🦀"] {
            let content = fill.repeat(HUGE / fill.len());
            let pre = json!({"hook_event_name": "PreToolUse", "tool_use_id": "c", "tool_name": "Write",
                "tool_input": {"file_path": "/p/a.rs", "content": content}});
            let post = json!({"hook_event_name": "PostToolUse", "tool_use_id": "c", "tool_name": "Write",
                "tool_input": {"file_path": "/p/a.rs", "content": content},
                "tool_response": {"type": "update", "content": content}, "duration_ms": 7});
            let (cut_pre, cut_post) = (payload(&pre), payload(&post));
            for line in [&cut_pre, &cut_post] {
                let bytes = serde_json::to_vec(line).expect("json").len();
                assert!(bytes < 16 * 1024, "{fill}: a line of {bytes} bytes");
            }
            assert_eq!(
                applied(&[&pre, &post]),
                applied(&[&cut_pre, &cut_post]),
                "{fill}: the cut line applies differently"
            );
        }
    }

    #[test]
    fn a8473m_the_longest_field_of_each_event_stays_under_16_kb() {
        let big = "🦀".repeat(HUGE / 4);
        let events = [
            json!({"hook_event_name": "PreToolUse", "tool_name": big, "tool_use_id": big,
                "tool_input": {"command": big, "file_path": big, "notebook_path": big,
                    "pattern": big, "query": big, "url": big, "questions": [{"question": big}]}}),
            json!({"hook_event_name": "PostToolUseFailure", "tool_use_id": big, "error": big, "tool_response": big}),
            json!({"hook_event_name": "Stop", "prompt_id": big, "last_assistant_message": big,
                "transcript_path": big, "usage": {"input_tokens": 5}}),
            json!({"hook_event_name": "UserPromptSubmit", "prompt": big, "session_id": big}),
            json!({"hook_event_name": "PostCompact", "compact_summary": big, "trigger": big}),
            json!({"hook_event_name": "Elicitation", "message": big, "mcp_server_name": big}),
            json!({"hook_event_name": "PermissionRequest", "tool_name": big,
                "tool_input": {"command": big, "questions": [{"question": big}]}}),
        ];
        for event in &events {
            let bytes = serde_json::to_vec(&payload(event)).expect("json").len();
            assert!(bytes < 16 * 1024, "{event:.60}: a line of {bytes} bytes");
        }
    }

    #[test]
    fn oc8711h_the_cut_tool_input_applies_as_the_whole_payload() {
        let big = "x".repeat(HUGE);
        for event in ["PreToolUse", "PermissionRequest"] {
            let whole = json!({"hook_event_name": event, "tool_use_id": "c", "tool_name": "Bash",
                "tool_input": {"command": "ls -la", "description": big}});
            let cut = payload(&whole);
            assert!(serde_json::to_vec(&cut).expect("json").len() < 16 * 1024);
            assert_eq!(applied(&[&whole]), applied(&[&cut]), "{event}");
        }
    }

    #[test]
    fn oc8711g_params_cut_each_long_string_and_keep_the_rest() {
        let cut = params(
            json!({"to": "you", "body": "x".repeat(HUGE), "n": [1, {"deep": "y".repeat(HUGE)}]}),
        );
        assert_eq!(cut["to"], "you");
        assert!(serde_json::to_vec(&cut).expect("json").len() < 16 * 1024);
        assert!(cut["n"][1]["deep"].as_str().expect("text").contains("cut"));
        let body = "x".repeat(5000);
        assert_eq!(params(json!({"body": body}))["body"], body);
    }

    #[test]
    fn a8473n_an_uncut_line_still_applies() {
        let pre = json!({"hook_event_name": "PreToolUse", "tool_use_id": "c", "tool_name": "Bash",
            "tool_input": {"command": "ls"}});
        let post =
            json!({"hook_event_name": "PostToolUse", "tool_use_id": "c", "tool_response": "a\nb"});
        let mut current = None;
        fold(&mut current, &pre, "/p", 1);
        fold(&mut current, &post, "/p", 2);
        let call = current.expect("a call").call;
        assert_eq!(
            (call.arguments.as_str(), call.result.as_deref()),
            ("{\n  \"command\": \"ls\"\n}", Some("a\nb"))
        );
    }
}
