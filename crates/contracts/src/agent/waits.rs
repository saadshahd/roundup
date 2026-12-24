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
    pub id: String,
    #[schemars(description = "The Wait's `id` from the Agent's node on `rail.tree`.")]
    pub wait: String,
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
