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
#[serde(tag = "op", rename_all = "kebab-case")]
pub enum BoardOp {
    Add {
        item: Box<BoardItem>,
    },
    #[schemars(
        description = "Replace an item's Excalidraw element: a move, resize, reshape, recolour or text edit."
    )]
    Update {
        id: String,
        #[specta(type = specta_typescript::Unknown)]
        element: Value,
    },
    Delete {
        id: String,
    },
    #[schemars(
        description = "Place a Library item on the Board: its elements are added as ordinary items you own, the item's top-left corner at `x`, `y`, each with a fresh id."
    )]
    Place {
        #[schemars(description = "A Library item's `id` or `name`, as `board.library` lists it.")]
        item: String,
        #[specta(type = specta_typescript::Number)]
        x: f64,
        #[specta(type = specta_typescript::Number)]
        y: f64,
    },
    Lock {
        id: String,
    },
    Unlock {
        id: String,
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
#[schemars(description = "List the Board library, the shapes every Board shares.")]
pub struct LibraryParams {
    #[schemars(
        description = "Accepted for symmetry with the other board methods; the Board library is the same for every home."
    )]
    #[serde(default)]
    pub home: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type, JsonSchema)]
pub struct LibraryEntry {
    #[schemars(description = "The Library item's id.")]
    pub id: String,
    #[schemars(description = "The item's name, or its id when it has none.")]
    pub name: String,
    #[specta(type = specta_typescript::Number)]
    pub width: f64,
    #[specta(type = specta_typescript::Number)]
    pub height: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "The Board library: each Library item's id, name and size, no elements.")]
pub struct Library {
    pub items: Vec<LibraryEntry>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "The Board library's Library items as Excalidraw's `.excalidrawlib` version 2 `libraryItems`: each a group of elements with an `id` and an optional `name`."
)]
pub struct LibraryItems {
    #[serde(rename = "libraryItems")]
    #[specta(type = Vec<specta_typescript::Unknown>)]
    pub library_items: Vec<Value>,
}
