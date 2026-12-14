use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::Actor;
use crate::text::Text;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum BoardItemKind {
    Stroke,
    Rect,
    Arrow,
    Text,
    Dot,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(untagged)]
#[schemars(
    description = "One value of a Board item's geometry: a measure, a flag, a label or a point list."
)]
pub enum GeometryValue {
    Measure(f64),
    Flag(bool),
    Label(String),
    Points(Vec<f64>),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "One item of a Workstream's Board. The Daemon stamps `owner` and `created_at` from the call that added it."
)]
pub struct BoardItem {
    #[schemars(description = "The id the caller chose for the item; unique on the Board.")]
    pub id: Text<128>,
    pub kind: BoardItemKind,
    #[schemars(description = "The Actor that added the item; the Daemon stamps it from the call.")]
    #[serde(default = "Actor::user")]
    #[specta(optional, type = Actor)]
    pub owner: Actor,
    pub x: f64,
    pub y: f64,
    #[schemars(
        description = "The App's own kind-specific geometry: a stroke's `points`, a rect's `w` and `h`, an arrow's `from` and `to`, a dot's `r`. The Daemon stores it and never reads it."
    )]
    #[serde(default)]
    pub geometry: std::collections::BTreeMap<String, GeometryValue>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = Option<String>)]
    pub text: Option<Text<256>>,
    #[serde(default)]
    #[specta(optional, type = specta_typescript::Number)]
    pub created_at: i64,
    #[schemars(
        description = "The kept lock: the Actor that locked the item, or `None` when none holds it."
    )]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = Actor)]
    pub locked_by: Option<Actor>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = Option<specta_typescript::Number>)]
    pub locked_at: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(tag = "op", rename_all = "kebab-case")]
pub enum BoardOp {
    Add { item: Box<BoardItem> },
    Move { id: String, x: f64, y: f64 },
    Delete { id: String },
    Lock { id: String },
    Unlock { id: String },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "Read one Workstream's Board.")]
pub struct ReadParams {
    #[schemars(
        description = "The Rail id of the Workstream whose Board to read; one Board per Workstream."
    )]
    pub home: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "A Workstream's Board.")]
pub struct Board {
    pub items: Vec<BoardItem>,
    #[schemars(
        description = "1 while the Board is empty, plus one with each edit that changed it. Guard `board.edit` with it; a mismatch is CONFLICT naming the current Revision."
    )]
    #[specta(type = specta_typescript::Number)]
    pub revision: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "Apply ops to one Workstream's Board in one transaction. `expectedRevision` is the Revision of your last `board.read`."
)]
pub struct EditParams {
    pub home: String,
    #[serde(rename = "expectedRevision")]
    #[specta(type = specta_typescript::Number)]
    pub expected_revision: u64,
    pub ops: Vec<BoardOp>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type, JsonSchema)]
pub struct EditResult {
    #[specta(type = specta_typescript::Number)]
    pub revision: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "One Actor's heartbeat: the board items its live gesture holds and what it is doing. Presence is ephemeral; it is never stored."
)]
pub struct PresenceParams {
    pub home: String,
    pub holding: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = Option<String>)]
    pub acting: Option<String>,
}
