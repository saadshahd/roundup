use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use specta::Type;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "HU200: `history.read`: the Project's past asks, newest first, at most 200 a call. `since` and `before` go by an ask's start (milliseconds); with `todo` the answer is that Todo's one entry."
)]
pub struct HistoryReadParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = specta_typescript::Number)]
    pub since: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = specta_typescript::Number)]
    pub before: Option<i64>,
    pub limit: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    pub todo: Option<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "lowercase")]
#[schemars(description = "HU200: what the session did, in the order it did it.")]
pub enum HistoryMarkKind {
    Image,
    Draft,
    Reply,
    Issue,
    Pr,
    Edit,
    Pad,
    Skill,
    Answer,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "HU200: one mark with its time; `number` for `issue` and `pr`, `name` for `skill`."
)]
pub struct HistoryMark {
    pub kind: HistoryMarkKind,
    #[specta(type = specta_typescript::Number)]
    pub at: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    pub number: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    pub name: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "HU200: an Agent's Todo, its linked PR and whether it is done.")]
pub struct HistoryTodo {
    pub id: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    pub pr: Option<u32>,
    pub done: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "HU200: an ask. `title` is at most 80 characters, empty when none or when the message holds it word for word; `from` is `user` or the id of the Actor that sent the message."
)]
pub struct HistoryAsk {
    pub id: String,
    pub engine: String,
    #[specta(type = specta_typescript::Number)]
    pub start: i64,
    #[specta(type = specta_typescript::Number)]
    pub end: i64,
    pub title: String,
    pub from: String,
    pub marks: Vec<HistoryMark>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    pub todo: Option<HistoryTodo>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "HU200: how many sessions the Project has in one engine, and how many could not be read."
)]
pub struct HistoryEngineCount {
    pub engine: String,
    pub sessions: u32,
    pub unreadable: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "HU200: the asks, newest first, and the count by engine. No message text is in it."
)]
pub struct HistoryRead {
    pub asks: Vec<HistoryAsk>,
    pub engines: Vec<HistoryEngineCount>,
}

pub const MAX_HISTORY_LIMIT: u32 = 200;
pub const MAX_HISTORY_TITLE: usize = 80;
