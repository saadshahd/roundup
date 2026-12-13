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
#[schemars(
    description = "One Agent, or every current Agent recursively inside a Workstream, including its Door."
)]
pub struct SetAlertLevelParams {
    #[schemars(
        description = "Absolute Project folder; prevents a Project-local id addressing another Project."
    )]
    pub project: String,
    pub id: String,
    pub level: AlertLevel,
}
