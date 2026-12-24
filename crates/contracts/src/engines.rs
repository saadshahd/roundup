use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use specta::Type;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "U11246b: the Engine Automatic would start a new Agent on now, and one line of why."
)]
pub struct EnginePick {
    pub engine: String,
    pub label: String,
    pub why: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "U11246b: when no Engine can take new work, the Engine whose limit returns first."
)]
pub struct EngineWait {
    pub engine: String,
    pub label: String,
    #[specta(type = specta_typescript::Number)]
    pub back: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "U11246c: one limit of an Engine: its label, the percent left and when it resets; `out` when none is left, and `resets_at` is then when it is back."
)]
pub struct EngineLimit {
    pub label: String,
    pub remaining_pct: u8,
    #[specta(type = specta_typescript::Number)]
    pub resets_at: i64,
    pub out: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "U11246c, U11246d: one Engine's row. `limits` is empty while nothing has been read; `free` is an Engine with no limit; `failed` is a last read that failed, with `limits` and `read_at` kept from the last good one."
)]
pub struct EngineRow {
    pub engine: String,
    pub label: String,
    pub plan: String,
    pub installed: bool,
    pub on: bool,
    pub free: bool,
    pub limits: Vec<EngineLimit>,
    #[specta(type = Option<specta_typescript::Number>)]
    pub read_at: Option<i64>,
    pub failed: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "U11246f: how many Agents roundup started on an Engine in the last 7 days, from the Daemon's own record of starts; `count` is null when the record cannot be read, which is not 0."
)]
pub struct EngineSessions {
    pub engine: String,
    pub count: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "U11246: `engines.status`, what Settings › Engines shows: the pick, the wait when nothing can start, a row per Engine, when the readings were taken, the Agents started in the last 7 days and when the Daemon began counting them."
)]
pub struct EnginesStatus {
    pub pick: Option<EnginePick>,
    pub wait: Option<EngineWait>,
    pub engines: Vec<EngineRow>,
    #[specta(type = Option<specta_typescript::Number>)]
    pub read_at: Option<i64>,
    pub sessions: Vec<EngineSessions>,
    #[specta(type = Option<specta_typescript::Number>)]
    pub counting_since: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(
    description = "U11246h: `engines.setOrder`, the owner's engine order for this Mac; Automatic takes the first Engine in it that is on and has limit left. OpenCode stays last."
)]
pub struct SetEngineOrder {
    pub order: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(description = "U11246e: `engines.setOn`, turn one Engine on or off for this Mac.")]
pub struct SetEngineOn {
    pub engine: String,
    pub on: bool,
}
