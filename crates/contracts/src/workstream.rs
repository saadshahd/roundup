use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use specta::Type;

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "A3308: the user's Auto choice for one Workstream.")]
pub struct AutoParams {
    pub id: String,
    pub auto: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase")]
#[schemars(description = "A3194: when a new Workstream's Door starts (the Start choice).")]
pub enum StartChoice {
    Now,
    Queued,
    AfterTodo { todo: u32 },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "`todo.startWorkstream`: a Workstream that owns the Todo `id`, started as `start` says."
)]
pub struct StartWorkstreamParams {
    pub id: u32,
    pub name: String,
    pub start: StartChoice,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "A3195: a Workstream in the Queue, with the failure of its last start when that failed."
)]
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

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "`workstream.queue`: the running count, the Project's cap and the entries in Queue order."
)]
pub struct QueueState {
    pub running: u32,
    pub cap: Option<u32>,
    pub entries: Vec<QueueEntry>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "`workstream.dequeue` and `workstream.startNow`.")]
pub struct QueuedWorkstream {
    pub workstream: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "`workstream.queueMove`: place the entry at `index` (from 0), clamped to the Queue's length."
)]
pub struct QueueMoveParams {
    pub workstream: String,
    pub index: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "`project.setWorkstreamCap`: an integer 1 or more, or `None` for no cap.")]
pub struct CapParams {
    #[specta(type = Option<specta_typescript::Number>)]
    pub cap: Option<serde_json::Value>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "One Agent to rewind and the turn to return it to.")]
pub struct RewindTurn {
    #[schemars(
        description = "A child of the Door's Workstream, direct or nested; never the Door itself."
    )]
    pub agent: String,
    #[schemars(
        description = "The provider's own id of the turn to return to: for Claude Code, the UUID of a user message\nin that Agent's conversation."
    )]
    pub turn: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "`workstream.rewind` (M5159b): ask each named Agent's provider to rewind through its own feature."
)]
pub struct RewindParams {
    pub id: String,
    #[schemars(description = "One entry per Agent; name every child to rewind them all.")]
    pub turns: Vec<RewindTurn>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "lowercase")]
#[schemars(description = "How one named Agent ended up.")]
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
    #[schemars(description = "Why it was `unavailable` or `failed`.")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = String)]
    pub reason: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "What `workstream.rewind` returns to the Door: one outcome per named Agent."
)]
pub struct Rewind {
    pub agents: Vec<RewindAgent>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "`workstream.clear_finished` (SCL8673a): the Door names the children it thinks are finished; the\nDaemon checks each against the rule and removes the ones that meet it."
)]
pub struct ClearFinishedParams {
    pub id: String,
    #[schemars(description = "Children of the Workstream, direct or nested, by name or id.")]
    #[serde(default)]
    pub agents: Vec<String>,
    #[schemars(description = "Todos by number.")]
    #[serde(default)]
    pub todos: Vec<u32>,
    #[schemars(description = "Pads by name.")]
    #[serde(default)]
    pub pads: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum ClearKind {
    Agent,
    Todo,
    Pad,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(description = "Why the Daemon kept a named item.")]
pub enum ClearRefusal {
    Unlanded,
    Asking,
    OpenTodo,
    BlockerOfOpenTodo,
    LinkedByOpenTodo,
    ShownMessage,
    Deliverable,
    NotFinished,
    NotInWorkstream,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "One named item, cleared or kept.")]
pub struct ClearItem {
    pub kind: ClearKind,
    #[schemars(description = "The Agent's Rail id, the Todo's number or the Pad's name.")]
    pub id: String,
    pub name: String,
    #[schemars(description = "Set on a kept item.")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = ClearRefusal)]
    pub reason: Option<ClearRefusal>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "What `workstream.clear_finished` returns: every cleared item, every refusal with its reason, and\nthe line the Door's summary carries."
)]
pub struct ClearFinished {
    pub cleared: Vec<ClearItem>,
    pub refused: Vec<ClearItem>,
    #[schemars(
        description = "Counts per kind (a kind with none is omitted) and the restore link, for the settlement\nsummary; `none cleared` when nothing was."
    )]
    pub summary: String,
    #[schemars(
        description = "The key the removals are retained under: `<operation>-agents` for `rail.restore`,\n`<operation>-todos` for `todo.restore` and `<operation>-pad-<n>` for `pad.restore`, `n` from 0\nin the order the cleared Pads are listed."
    )]
    pub operation: String,
}
