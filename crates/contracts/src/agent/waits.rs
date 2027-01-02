use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use specta::Type;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(description = "AW1: what an Agent waits for.")]
pub enum WaitKind {
    Wake,
    Ask,
    Shell,
    BackgroundAgents,
    TodoBlocker,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "AW1: one thing an Agent stays idle for.")]
pub struct Wait {
    #[schemars(description = "What `agent.wait_end` takes as `wait`.")]
    pub id: String,
    pub kind: WaitKind,
    #[schemars(
        description = "What the row reads: the Agent waited on, the script's file name, `2 background Agents` or `#12`."
    )]
    pub name: String,
    #[schemars(description = "A shell's full command.")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = String)]
    pub command: Option<String>,
    #[schemars(description = "Whether `agent.wait_end` can end it: only a wake or an ask.")]
    pub endable: bool,
    #[schemars(description = "When it began, in ms; absent when unknown.")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = specta_typescript::Number)]
    pub since: Option<i64>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "AW3, AW4: end one Wait of an Agent.")]
pub struct WaitEndParams {
    #[schemars(description = "The waiting Agent; an Agent names only itself.")]
    #[serde(deserialize_with = "crate::agent::agent_id::deserialize")]
    #[schemars(schema_with = "crate::agent::agent_id::schema")]
    #[specta(type = String)]
    pub id: String,
    #[serde(deserialize_with = "wait_id")]
    #[schemars(schema_with = "wait_id_schema")]
    #[specta(type = String)]
    pub wait: String,
}

fn wait_id<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<String, D::Error> {
    let sent = serde_json::Value::deserialize(deserializer)?;
    match &sent {
        serde_json::Value::Number(n) if n.is_u64() => Ok(n.to_string()),
        serde_json::Value::String(s) if is_wait_id(s) => Ok(s.clone()),
        _ => Err(serde::de::Error::custom(format!(
            "wait must be a whole number or a Wait id such as wake:12, not {sent}"
        ))),
    }
}

fn is_wait_id(text: &str) -> bool {
    let digits = match text.split_once(':') {
        Some(("wake" | "ask" | "shell" | "todo", rest)) => rest,
        Some(_) => "",
        None if text == "background_agents" => return true,
        None => text,
    };
    !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit())
}

fn wait_id_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
    schemars::json_schema!({
        "description": "The Wait's `id` from the Agent's node on `rail.tree`: an integer, or a string of digits, optionally after a kind and a colon.",
        "anyOf": [
            {"type": "integer", "minimum": 0},
            {"type": "string", "pattern": "^((wake|ask|shell|todo):)?[0-9]+$|^background_agents$"}
        ]
    })
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "AW5: what `agent.wait_end` returns.")]
pub struct WaitEnded {
    pub wait: String,
    #[schemars(
        description = "True when the Wait had already ended before the call; nothing was written."
    )]
    pub already_ended: bool,
}
