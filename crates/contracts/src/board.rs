use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use specta::Type;

use crate::Actor;
use crate::text::Text;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "One item of a Workstream's Board. The Daemon stamps `owner` and `created_at` from the call that added it."
)]
pub struct BoardItem {
    #[schemars(description = "The id the caller chose for the item; unique on the Board.")]
    pub id: Text<128>,
    #[schemars(description = "The Actor that added the item; the Daemon stamps it from the call.")]
    #[serde(default = "Actor::user")]
    #[specta(optional, type = Actor)]
    pub owner: Actor,
    #[schemars(
        description = "The item's Excalidraw element as JSON (https://docs.excalidraw.com/docs/codebase/json-schema): its `type` (rectangle, diamond, ellipse, arrow, line, freedraw, text, frame or embeddable), `x`, `y` and the fields that type uses, such as `width`, `height`, `points`, `text` and `strokeColor`. Fields left out take Excalidraw's defaults. The Daemon stores it unchanged and never reads it."
    )]
    #[specta(type = specta_typescript::Unknown)]
    pub element: Value,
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
#[schemars(description = "An item named by its `id`; other fields are ignored.")]
pub struct ItemRef {
    pub id: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(tag = "op", rename_all = "kebab-case")]
pub enum BoardOp {
    #[schemars(
        description = "Add `item`, an object holding the item's `id` and Excalidraw `element`."
    )]
    Add { item: Box<BoardItem> },
    #[schemars(
        description = "Replace an item's Excalidraw element: a move, resize, reshape, recolour or text edit."
    )]
    Update {
        id: String,
        #[specta(type = specta_typescript::Unknown)]
        element: Value,
    },
    #[schemars(
        description = "Takes `id` at its top level, as {\"op\":\"delete\",\"id\":\"w1\"}, or an `item` holding it, as {\"op\":\"delete\",\"item\":{\"id\":\"w1\"}}."
    )]
    Delete {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[specta(optional, type = String)]
        id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[specta(optional, type = ItemRef)]
        item: Option<ItemRef>,
    },
    #[schemars(
        description = "Takes `id` at its top level, as {\"op\":\"lock\",\"id\":\"w1\"}, or an `item` holding it, as {\"op\":\"lock\",\"item\":{\"id\":\"w1\"}}."
    )]
    Lock {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[specta(optional, type = String)]
        id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[specta(optional, type = ItemRef)]
        item: Option<ItemRef>,
    },
    #[schemars(
        description = "Takes `id` at its top level, as {\"op\":\"unlock\",\"id\":\"w1\"}, or an `item` holding it, as {\"op\":\"unlock\",\"item\":{\"id\":\"w1\"}}."
    )]
    Unlock {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[specta(optional, type = String)]
        id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[specta(optional, type = ItemRef)]
        item: Option<ItemRef>,
    },
    #[schemars(
        description = "Place a Board library item: its elements become ordinary items you own, with fresh ids and the item's top-left corner at `x`, `y`. `item` is the Library item's id or name; one that names no item, or two, fails with no change."
    )]
    Place {
        item: String,
        #[specta(type = specta_typescript::Number)]
        x: f64,
        #[specta(type = specta_typescript::Number)]
        y: f64,
    },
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
#[schemars(description = "Read one Workstream's Board.")]
pub struct BoardReadParams {
    #[schemars(
        description = "The Rail id of the Workstream whose Board to read. Left out, an Agent reads the Board of the Workstream it works under."
    )]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = String)]
    pub home: Option<String>,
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

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "One Actor present on a Workstream's Board: its `actor`, any shapes its live gesture holds (`holding`), what it is doing (`acting`) and `age_ms`, the milliseconds since its last presence or Board edit."
)]
pub struct PresentActor {
    pub actor: Actor,
    #[serde(default)]
    pub holding: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = Option<String>)]
    pub acting: Option<String>,
    #[schemars(
        description = "Milliseconds since this Actor's last presence or Board edit; entries at or above 30 000 ms are absent."
    )]
    #[specta(type = specta_typescript::Number)]
    pub age_ms: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "The Actors present on a Workstream's Board within the last 30 seconds. Presence is ephemeral and never stored."
)]
pub struct Presence {
    pub actors: Vec<PresentActor>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "List the Board library. The library is the user's, the same on every Board; `home` changes nothing."
)]
pub struct LibraryParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = Option<String>)]
    pub home: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "One Library item: its id, its name (its id when it has none) and the size of its elements' bounds."
)]
pub struct LibraryItem {
    pub id: String,
    pub name: String,
    #[specta(type = specta_typescript::Number)]
    pub width: f64,
    #[specta(type = specta_typescript::Number)]
    pub height: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type, JsonSchema)]
pub struct Library {
    pub items: Vec<LibraryItem>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "The Board library's items in Excalidraw's own `.excalidrawlib` version 2 form, elements included."
)]
pub struct LibraryItems {
    #[serde(rename = "libraryItems")]
    #[specta(type = Vec<specta_typescript::Unknown>)]
    pub library_items: Vec<Value>,
}
