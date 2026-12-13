//! RM9814: moving a Rail item and its children to another open Project, as an export on the
//! source Daemon and an import on the target's.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use specta::Type;

use super::RailNode;

/// The Rail node to move; it takes every node below it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
pub struct MoveToProjectParams {
    pub id: String,
}

/// An Agent's stored conversation as the Adapter keeps it: the session id and its complete records.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
pub struct MovedConversation {
    pub session: String,
    pub records: String,
    #[serde(default)]
    #[specta(optional)]
    pub yolo: bool,
}

/// One node of a moving item, with what the source Daemon holds for it apart from the row.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type, JsonSchema)]
pub struct MovedNode {
    pub node: RailNode,
    #[serde(default)]
    #[specta(optional)]
    pub conversation: Option<MovedConversation>,
    /// The Agent's Worktree in the source holds work worth carrying (`refs/roundup/saved/…`).
    #[serde(default)]
    #[specta(optional)]
    pub saved_work: bool,
}

/// What `rail.moveToProject` reads from the source Project: the item first, every node's parent
/// before it. The source keeps all of it until the App removes it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type, JsonSchema)]
pub struct RailMove {
    /// The source Project's folder, where the saved work of the Agents is read from.
    pub from_dir: String,
    pub nodes: Vec<MovedNode>,
}

/// The id a moved node has in the target.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
pub struct MovedId {
    pub from: String,
    pub to: String,
}

/// What `rail.moveFromProject` made in the target Project.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
pub struct RailMoved {
    pub ids: Vec<MovedId>,
    /// One plain line per Agent that works in the Project's folder, or without its saved work.
    pub notes: Vec<String>,
}
