//! Workstream settings and Queue.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use specta::Type;

/// A3308: the user's Auto choice for one Workstream.
#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
pub struct AutoParams {
    pub id: String,
    pub auto: bool,
}

/// A3194: when a new Workstream's Door starts (the Start choice).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum StartChoice {
    Now,
    Queued,
    AfterTodo { todo: u32 },
}

/// `todo.startWorkstream`: a Workstream that owns the Todo `id`, started as `start` says.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
pub struct StartWorkstreamParams {
    pub id: u32,
    pub name: String,
    pub start: StartChoice,
}

/// A3195: a Workstream in the Queue, with the failure of its last start when that failed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
pub struct QueueEntry {
    pub workstream: String,
    pub start: StartChoice,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = QueueFailure)]
    pub failure: Option<QueueFailure>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
pub struct QueueFailure {
    #[specta(type = specta_typescript::BigInt)]
    pub code: i64,
    pub message: String,
}

/// `workstream.queue`: the running count, the Project's cap and the entries in Queue order.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
pub struct QueueState {
    pub running: u32,
    pub cap: Option<u32>,
    pub entries: Vec<QueueEntry>,
}

/// `workstream.dequeue` and `workstream.startNow`.
#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
pub struct QueuedWorkstream {
    pub workstream: String,
}

/// `workstream.queueMove`: place the entry at `index` (from 0), clamped to the Queue's length.
#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
pub struct QueueMoveParams {
    pub workstream: String,
    pub index: u32,
}

/// `project.setWorkstreamCap`: an integer 1 or more, or `None` for no cap.
#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
pub struct CapParams {
    #[specta(type = Option<specta_typescript::Number>)]
    pub cap: Option<serde_json::Value>,
}

/// One Agent to rewind and the turn to return it to.
#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
pub struct RewindTurn {
    /// A child of the Door's Workstream, direct or nested; never the Door itself.
    pub agent: String,
    /// The provider's own id of the turn to return to: for Claude Code, the UUID of a user message
    /// in that Agent's conversation.
    pub turn: String,
}

/// `workstream.rewind` (M5159b): ask each named Agent's provider to rewind through its own feature.
#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
pub struct RewindParams {
    pub id: String,
    /// One entry per Agent; name every child to rewind them all.
    pub turns: Vec<RewindTurn>,
}

/// How one named Agent ended up.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum RewindState {
    Rewound,
    Unavailable,
    Failed,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
pub struct RewindAgent {
    pub agent: String,
    pub name: String,
    pub state: RewindState,
    /// Why it was `unavailable` or `failed`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = String)]
    pub reason: Option<String>,
}

/// What `workstream.rewind` returns to the Door: one outcome per named Agent.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
pub struct Rewind {
    pub agents: Vec<RewindAgent>,
}

/// `workstream.clear_finished` (SCL8673a): the Door names the children it thinks are finished; the
/// Daemon checks each against the rule and removes the ones that meet it.
#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
pub struct ClearFinishedParams {
    pub id: String,
    /// Children of the Workstream, direct or nested, by name or id.
    #[serde(default)]
    pub agents: Vec<String>,
    /// Todos by number.
    #[serde(default)]
    pub todos: Vec<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum ClearKind {
    Agent,
    Todo,
    Pad,
}

/// Why the Daemon kept a named item.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ClearRefusal {
    Unlanded,
    Asking,
    OpenTodo,
    BlockerOfOpenTodo,
    NotFinished,
    NotInWorkstream,
}

/// One named item, cleared or kept.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
pub struct ClearItem {
    pub kind: ClearKind,
    /// The Agent's Rail id or the Todo's number, or the Pad's name for a clear from before PA10.
    pub id: String,
    pub name: String,
    /// Set on a kept item.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = ClearRefusal)]
    pub reason: Option<ClearRefusal>,
}

/// What `workstream.clear_finished` returns: every cleared item, every refusal with its reason, and
/// the line the Door's summary carries.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
pub struct ClearFinished {
    pub cleared: Vec<ClearItem>,
    pub refused: Vec<ClearItem>,
    /// Counts per kind (a kind with none is omitted) and the restore link, for the settlement
    /// summary; `none cleared` when nothing was.
    pub summary: String,
    /// The key the removals are retained under: `<operation>-agents` for `rail.restore`,
    /// `<operation>-todos` for `todo.restore`.
    pub operation: String,
}
