use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use specta::Type;

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "PVA5: a child Agent's `PermissionRequest` hook payload, asked whether roundup allows it."
)]
pub struct PermissionParams {
    #[serde(deserialize_with = "crate::agent::agent_id::deserialize")]
    #[schemars(schema_with = "crate::agent::agent_id::schema")]
    #[specta(type = String)]
    pub id: String,
    #[specta(type = std::collections::BTreeMap<String, specta_typescript::Unknown>)]
    pub payload: Value,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "PVA5: `allow` is true only when the advisor approved the call in time; false leaves the prompt to the user."
)]
pub struct PermissionVerdict {
    pub allow: bool,
}
