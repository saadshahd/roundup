use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use specta::Type;

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "U7889a: the shell commands an Agent printed, in the order it printed them, each once."
)]
pub struct PrintedCommands {
    pub commands: Vec<String>,
    #[schemars(
        description = "TR8929e: when, in seconds since the Unix epoch, the Daemon read the record behind `commands`."
    )]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = specta_typescript::Number)]
    pub read_at: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "OC8788e: the printed commands of one Agent, sent when the list changes.")]
pub struct PrintedCommandsEvent {
    pub id: String,
    pub commands: Vec<String>,
    #[schemars(description = "TR8929e: as `PrintedCommands::read_at`.")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = specta_typescript::Number)]
    pub read_at: Option<u64>,
}
