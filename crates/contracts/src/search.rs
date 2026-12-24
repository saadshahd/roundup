use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use specta::Type;

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "`limit` defaults to 50, its cap.")]
pub struct FindParams {
    pub query: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    pub limit: Option<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum SearchKind {
    Agent,
    Pad,
    Todo,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "A matched word: UTF-16 code unit offsets into `SearchHit.snippet`.")]
pub struct Span {
    pub start: u32,
    pub end: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "`id` is the Agent or Todo id, or the Pad name, as a string. `removed` marks an Agent that has left the Rail. `said` is the id of the Message that holds the words, sent by or to that Agent."
)]
pub struct SearchHit {
    pub kind: SearchKind,
    pub id: String,
    pub title: String,
    pub snippet: String,
    pub ranges: Vec<Span>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[specta(optional)]
    pub removed: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = u32)]
    pub said: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "The ranked hits, and whether a further hit exists beyond `limit`. `loose`: nothing held the words together as typed, so a word was respelt or left out, or `hits` is empty."
)]
pub struct Found {
    pub hits: Vec<SearchHit>,
    pub more: bool,
    pub loose: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "What an Agent that has left the Rail was asked. `done` is its Done when. `removed_at` is in milliseconds, absent when no removal was recorded."
)]
pub struct RemovedAgent {
    pub name: String,
    pub ask: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = String)]
    pub done: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = specta_typescript::Number)]
    pub removed_at: Option<i64>,
}
