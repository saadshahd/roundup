use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use specta::Type;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(description = "WTK1: `rail.tokens`, the Workstream to count tokens for.")]
pub struct TokensParams {
    pub workstream: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "WTK1: the Workstream's Agents: how many, and their tokens; `tokens` is null when an Agent's transcript cannot be read, which is not 0."
)]
pub struct AgentsTokens {
    pub count: u32,
    #[specta(type = Option<specta_typescript::Number>)]
    pub tokens: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "WTK3: one limit of an Engine and the Workstream's estimated share of it in percent; `share` is null when the limit is unread, failed or out, the Engine is free, or nothing was used in its window."
)]
pub struct LimitShare {
    pub label: String,
    pub share: Option<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "WTK1, WTK3: what the Workstream spent on one Engine and a share per limit of that Engine; shares are never added across Engines."
)]
pub struct EngineTokens {
    pub engine: String,
    pub label: String,
    #[specta(type = Option<specta_typescript::Number>)]
    pub tokens: Option<u64>,
    pub limits: Vec<LimitShare>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "WTK1, WTK2: `rail.tokens`: the tokens a Workstream's Door and Agents spent, input, output and cache-writing, cache-reading not counted. `at_least` is true when a transcript could not be read and `total` leaves it out. Shares are estimates."
)]
pub struct WorkstreamTokens {
    #[specta(type = specta_typescript::Number)]
    pub total: u64,
    pub at_least: bool,
    #[specta(type = Option<specta_typescript::Number>)]
    pub door: Option<u64>,
    pub agents: AgentsTokens,
    pub engines: Vec<EngineTokens>,
}
