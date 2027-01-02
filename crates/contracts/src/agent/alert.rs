use super::*;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum AlertLevel {
    #[default]
    Default,
    All,
    Quiet,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "RLT1: root nodes to move into Later, or back out of it.")]
pub struct SetLaterParams {
    pub ids: Vec<String>,
    pub later: bool,
    #[serde(default)]
    #[specta(optional, type = Option<specta_typescript::Number>)]
    pub until: Option<i64>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "RPA2: Agents and Workstreams to settle, or to bring back.")]
pub struct SetSettledParams {
    pub ids: Vec<String>,
    pub settled: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "One Agent, or every current Agent recursively inside a Workstream, including its Door."
)]
pub struct SetAlertLevelParams {
    #[schemars(
        description = "Absolute Project folder; prevents a Project-local id addressing another Project."
    )]
    pub project: String,
    #[serde(deserialize_with = "crate::agent::agent_id::deserialize")]
    #[schemars(schema_with = "crate::agent::agent_id::schema")]
    #[specta(type = String)]
    pub id: String,
    pub level: AlertLevel,
}
