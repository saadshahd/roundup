use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use specta::Type;

use crate::common::Status;

pub(crate) mod agent_id;
mod order;
mod order_schema;
pub use order_schema::*;
mod call_paths;
pub use call_paths::*;
mod owned;
pub use owned::*;
mod printed;
pub use printed::{PrintedCommands, PrintedCommandsEvent};
mod changed;
pub use changed::*;
mod comparison;
pub use comparison::*;
mod spot;
pub use spot::*;
mod remote_main;
pub use remote_main::{FetchedMain, RemoteMain};
mod alert;
pub use alert::{AlertLevel, SetAlertLevelParams, SetLaterParams, SetSettledParams};
mod state;
pub use state::{FinalText, FinalTextKind, WorkstreamState};
mod digest;
pub use digest::{Digest, DigestEntry, DigestItem};
mod ordinal;
pub use ordinal::Ordinal;
mod rail_move;
pub use rail_move::*;
mod rail_node;
pub use rail_node::{
    AgentNode, DoorFacts, ExtensionNode, ExtensionState, GroupNode, NodeBase, Place, PrNeed,
    RailNode, Role, WorkstreamNode,
};
mod waits;
pub use waits::{Wait, WaitEndParams, WaitEnded, WaitKind};
mod worktree_facts;
pub use worktree_facts::*;
mod permission;
pub use permission::{PermissionParams, PermissionVerdict};
mod worktree;
pub use worktree::{AdoptParams, Adoptable, Worktree};
mod launch;
pub use launch::{
    CallItADayParams, CalledItADay, CheckReportParams, CreateModeParams, CreateWorkstreamParams,
    DayEnded, DayKept, Extras, ExtrasAddParams, HandoffParams, LaunchParams, ModeRestartParams,
    PermissionMode, PickUpFailure, PickUpParams, PickUpResult, PickedUp, Pin, PinCheck,
    PinCheckKind, SpawnGroup, SpawnParams, SpawnRole, StartAttribution, StartDoorParams,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum NodeKind {
    Group,
    Workstream,
    Agent,
    Extension,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "kebab-case")]
#[schemars(
    description = "A34: what a Workstream's removal took off the Rail, the Todos and the Pads."
)]
pub enum RemovalKind {
    Agent,
    Todo,
    Pad,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "kebab-case")]
#[schemars(description = "A34: why a Workstream's removal kept an item at the Project root.")]
pub enum KeptReason {
    Running,
    Dirty,
    Ahead,
    Open,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "A34: one item `rail.remove` of a Workstream deleted.")]
pub struct RemovedItem {
    pub id: String,
    pub kind: RemovalKind,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "A34: one item `rail.remove` of a Workstream moved to the Project root.")]
pub struct KeptItem {
    pub id: String,
    pub kind: RemovalKind,
    pub name: String,
    pub reason: KeptReason,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "A34: what `rail.remove` of a Workstream returns.")]
pub struct Removal {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[specta(optional)]
    pub selection: Vec<String>,
    pub removed: Vec<RemovedItem>,
    pub kept: Vec<KeptItem>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    pub deletion: Option<Deletion>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "lowercase")]
#[schemars(description = "Which contents the user chose to remove from a Workstream.")]
pub enum RemoveScope {
    #[default]
    This,
    All,
}

pub type OperationKey = crate::Text<256, { crate::text::NONEMPTY }>;

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "A client key requests data-only removal; omission keeps irreversible removal's consent path."
)]
pub struct RemoveParams {
    #[serde(deserialize_with = "crate::agent::agent_id::deserialize")]
    #[schemars(schema_with = "crate::agent::agent_id::schema")]
    #[specta(type = String)]
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    pub scope: Option<RemoveScope>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    pub operation: Option<OperationKey>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "Captured selection; every target uses its default removal scope. A key requests data-only retention."
)]
pub struct RemoveSelectionParams {
    pub ids: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    pub operation: Option<OperationKey>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "Authority is retained by the Project, never supplied as a replacement graph."
)]
pub struct DeletionParams {
    pub project: String,
    pub operation: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "Reapply only the retained restored boundary. Read `restoration` from the successful\nrestore/deletion receipt; retry the same request after an unknown reply. Conflicting\nplacement, identity or authority refuses atomically and leaves the source retryable."
)]
pub struct RedoParams {
    pub project: String,
    pub source: String,
    pub restoration: String,
    pub operation: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
pub struct Deletion {
    pub project: String,
    pub operation: String,
    pub id: String,
    pub restored: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    pub restoration: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "What `agent.worktreeState` returns (G3): commits only the branch has, commits only the Base\nhas, and whether the Worktree has a staged, unstaged or untracked change outside `.roundup/`."
)]
pub struct WorktreeState {
    pub ahead: u32,
    pub behind: u32,
    pub dirty: bool,
    #[schemars(
        description = "LR8672b: the changed files the Base's remote already holds; `dirty` leaves them out."
    )]
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[specta(optional, type = Vec<String>)]
    pub landed: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = WorktreeCi)]
    pub ci: Option<WorktreeCi>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = WorktreePr)]
    pub pr: Option<WorktreePr>,
    #[schemars(
        description = "GRC1: GitHub is refusing calls, and this kept PR's read was refused or had to wait. Omitted otherwise."
    )]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = bool)]
    pub github_refusing: Option<bool>,
    #[schemars(
        description = "U7371b: the branch's commits are all in the Base or its upstream. Omitted otherwise."
    )]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = bool)]
    pub integrated: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = WorktreeEvidence)]
    pub evidence: Option<WorktreeEvidence>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "OC8788a: the Worktree state of one Agent, sent when it changes.")]
pub struct WorktreeStateEvent {
    pub id: String,
    pub state: WorktreeState,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "What `agent.land` returns (G4): the commit the Base points at after Landing."
)]
pub struct Landed {
    pub base: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(tag = "kind", rename_all = "kebab-case")]
#[schemars(
    description = "O1: what an Agent or a Door holds before it works, exactly one of a Work order (the ask and\nwhat it must not do) or a Clarification order (the open question that comes first)."
)]
pub enum Order {
    Work {
        #[schemars(
            description = "O14, O18: the short name of the order, at most six words (JSON Schema has no word count); absent from an old caller's JSON."
        )]
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[specta(optional, type = String)]
        title: Option<String>,
        #[schemars(
            description = "O7, O22: what the Agent is asked to do, one short line; over 200 characters it is shown cut and the whole text is kept."
        )]
        ask: String,
        #[schemars(
            description = "O7, O18: how the Agent knows it is done, with no length cap; absent from an old caller's JSON."
        )]
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[specta(optional, type = String)]
        done: Option<String>,
        #[schemars(
            description = "O7, O18: what the Agent must not do; no cap on the count or on each limit."
        )]
        limits: Vec<String>,
    },
    Clarification {
        question: String,
    },
}

pub const ASK_CAP: usize = 200;

pub const TITLE_CAP: usize = 6;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "U6248b: where an Agent's resume stands. `at` is when, in milliseconds since the Unix epoch, the\nnext resume is sent; `None` once the third was sent, when the row offers Resume."
)]
pub struct ResumeWait {
    #[specta(type = Option<specta_typescript::Number>)]
    pub at: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "A2681a: display data from a closed Agent's saved conversation, never authority."
)]
pub struct ConversationOverview {
    pub program: String,
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = String)]
    pub name: Option<String>,
    #[schemars(
        description = "Input tokens occupying the last reply's context window; excludes generated output."
    )]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = specta_typescript::Number)]
    pub used: Option<u64>,
    #[schemars(
        description = "Model context capacity in tokens; absent for an unrecognized model id."
    )]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = specta_typescript::Number)]
    pub limit: Option<u64>,
    #[schemars(
        description = "A2681d: what Claude Code itself measured fills `used`, in display order; absent when it\nwrote no usable split."
    )]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = Vec<ContextPart>)]
    pub context_parts: Option<Vec<ContextPart>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = ConversationCard)]
    pub card: Option<ConversationCard>,
    #[schemars(
        description = "TR8929e: when, in seconds since the Unix epoch, the Daemon read the transcript this copy comes from."
    )]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = specta_typescript::Number)]
    pub read_at: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "A2681d: one measured part of the context.")]
pub struct ContextPart {
    pub kind: ContextPartKind,
    #[specta(type = specta_typescript::Number)]
    pub tokens: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "kebab-case")]
#[schemars(
    description = "A2681d: `Other` is the remainder of `used` no measured part accounts for."
)]
pub enum ContextPartKind {
    System,
    Tools,
    Files,
    Conversation,
    Other,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "A2681c: the available parts of the conversation's latest card.")]
pub struct ConversationCard {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = String)]
    pub intent: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = String)]
    pub shape: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = Vec<String>)]
    pub facts: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = String)]
    pub outcome: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "kebab-case")]
#[schemars(
    description = "B51: the outcome of checking an Agent's Claude inbox: `ok`, `missing` (absent or not writable)\nor `mismatch` (present, listing a messaging protocol the adapter does not speak)."
)]
pub enum Inbox {
    Ok,
    Missing,
    Mismatch,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "F5: one process found by name under a Door, by its pid and the command line `ps` printed."
)]
pub struct Stray {
    pub pid: u32,
    pub command: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "The `agent.stray` event: the Door `id` now holds exactly `stray`.")]
pub struct StrayEvent {
    pub id: String,
    pub stray: Vec<Stray>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "kebab-case")]
#[schemars(
    description = "E6: `pending` from the start, `up` once `agent.channelUp` arrived, `missing` when it had not\nwithin the Daemon's deadline."
)]
pub enum Channel {
    Pending,
    Up,
    Missing,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "The `agent.channel` event: Agent `id`'s Channel changed.")]
pub struct ChannelEvent {
    pub id: String,
    pub channel: Channel,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "What `agent.brief` returns (E3): the text `rup context` prints, verbatim."
)]
pub struct Brief {
    pub stdout: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "A31: one Skill a Door can call, by the name the user types after `/`.")]
pub struct Skill {
    pub name: String,
    #[schemars(description = "One line of at most 160 characters; empty when the Skill has none.")]
    pub description: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "What `agent.skills` returns (A31), sorted by `name`.")]
pub struct Skills {
    pub skills: Vec<Skill>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "kebab-case")]
#[schemars(
    description = "The node an Agent sits under: a Workstream with no running Door, or an Agent (a Door or the Agent that started it)."
)]
pub enum ParentNode {
    Group,
    Agent,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
pub struct ContextSelf {
    pub id: String,
    pub name: String,
    pub status: Status,
    #[schemars(description = "O4: the Agent's own order; `None` for a Terminal.")]
    pub order: Option<Order>,
    #[schemars(
        description = "A8645g: what the parent wrote for this Agent's task at its spawn; absent when it has none."
    )]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = Pin)]
    pub pin: Option<Pin>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
pub struct ContextParent {
    pub id: String,
    pub name: String,
    pub node: ParentNode,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "Who a Message for help goes to: a Door's id, or the user's Actor id.")]
pub struct ContextAsk {
    pub to: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
pub struct ContextPeer {
    pub id: String,
    pub name: String,
    pub status: Status,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
pub struct ContextTodo {
    pub id: u32,
    pub title: String,
    pub blocked: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "B41, B56a: ask to be woken when the named Agents finish, or after a deadline."
)]
pub struct WakeParams {
    #[schemars(description = "The Agents to wait on, one to twenty, none of them yourself.")]
    pub ids: Vec<String>,
    #[schemars(
        description = "Wake when the first of them finishes; the default is when every one has."
    )]
    #[serde(default)]
    #[specta(optional, type = bool)]
    pub any: Option<bool>,
    #[schemars(
        description = "Minutes until the request fires as a deadline if unfinished, 1 to 1440; default 60."
    )]
    #[serde(default)]
    #[specta(optional, type = u32)]
    pub within: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "What `agent.wake` returns (B41, B48): the request's number, whether it already fired, and,\nwhen it did not, why the request waits."
)]
pub struct Woken {
    pub id: u32,
    pub fired: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = String)]
    pub why: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "What `agent.context` returns (E2).")]
pub struct Context {
    #[serde(rename = "self")]
    pub this: ContextSelf,
    pub parent: Option<ContextParent>,
    pub ask: ContextAsk,
    pub peers: Vec<ContextPeer>,
    pub todos: Vec<ContextTodo>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "X11: start `command` in a Run owned by Agent `id`; `cwd` defaults to its Worktree, else its cwd."
)]
pub struct RunParams {
    #[schemars(
        description = "U4590: initial PTY columns; absent keeps the hostless 80-column default."
    )]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = u16)]
    pub cols: Option<u16>,
    #[schemars(description = "U4590: initial PTY rows; absent keeps the hostless 24-row default.")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = u16)]
    pub rows: Option<u16>,

    #[serde(deserialize_with = "crate::agent::agent_id::deserialize")]
    #[schemars(schema_with = "crate::agent::agent_id::schema")]
    #[specta(type = String)]
    pub id: String,
    pub command: Vec<String>,
    #[serde(default)]
    #[specta(optional, type = String)]
    pub cwd: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "U7889c: run one of `id`'s printed commands in a shell the Agent owns.")]
pub struct RunPrintedParams {
    #[serde(deserialize_with = "crate::agent::agent_id::deserialize")]
    #[schemars(schema_with = "crate::agent::agent_id::schema")]
    #[specta(type = String)]
    pub id: String,
    pub command: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(
    description = "What `agent.worktreeState` takes: the Agent, and whether the Daemon runs git whatever moved\nsince its last read (RWM1b). Removal sets it."
)]
pub struct WorktreeStateParams {
    #[serde(deserialize_with = "crate::agent::agent_id::deserialize")]
    #[schemars(schema_with = "crate::agent::agent_id::schema")]
    #[specta(type = String)]
    pub id: String,
    #[serde(default)]
    #[specta(optional)]
    pub fresh: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
pub struct NodeId {
    #[serde(deserialize_with = "crate::agent::agent_id::deserialize")]
    #[schemars(schema_with = "crate::agent::agent_id::schema")]
    #[specta(type = String)]
    pub id: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "lowercase")]
#[schemars(description = "Permission prompt selection for the next Attempt.")]
pub enum ResumeMode {
    #[default]
    Normal,
    Yolo,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(tag = "kind", rename_all = "lowercase")]
#[schemars(description = "Exact retained content, independent of the mutable current Order.")]
pub enum Instruction {
    Order { order: Order },
    Message { message: u32, text: String },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "A never-reused revision in its Project, attributed to the original Rail identities."
)]
pub struct InstructionRevision {
    pub revision: String,
    pub agent: String,
    pub workstream: Option<String>,
    #[serde(flatten)]
    pub instruction: Instruction,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "lowercase")]
#[schemars(
    description = "Delivery facts do not establish completion, acceptance or verification of work."
)]
pub enum InstructionState {
    Prepared,
    Uncertain,
    Submitted,
    Refused,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "Exact text at delivery admission, bound to its original Attempt and revision.\nPrepared has not entered the writer; uncertain never authorizes blind replay."
)]
pub struct InstructionDelivery {
    pub id: String,
    pub revision: String,
    pub attempt: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    #[specta(optional)]
    pub text: String,
    pub state: InstructionState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = String)]
    pub cause: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "Read-only instruction history. Home follows placement; attribution never follows names."
)]
pub struct Instructions {
    pub project: String,
    pub home: Option<String>,
    pub current: Option<String>,
    pub revisions: Vec<InstructionRevision>,
    pub deliveries: Vec<InstructionDelivery>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "Omission retains exited-Agent-only resume; an explicit mode also restarts a running target."
)]
pub struct ResumeParams {
    #[schemars(
        description = "U3801: only the user selects permissions for this launch; omission keeps vendor defaults."
    )]
    #[serde(
        default,
        rename = "permissionMode",
        skip_serializing_if = "Option::is_none"
    )]
    #[specta(optional, type = PermissionMode)]
    #[schemars(skip)]
    pub permission_mode: Option<PermissionMode>,

    #[serde(deserialize_with = "crate::agent::agent_id::deserialize")]
    #[schemars(schema_with = "crate::agent::agent_id::schema")]
    #[specta(type = String)]
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = ResumeMode)]
    pub mode: Option<ResumeMode>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "A Steer: `text` sent to the running Agent `id` as its next prompt (H11)."
)]
pub struct PromptParams {
    #[serde(deserialize_with = "crate::agent::agent_id::deserialize")]
    #[schemars(schema_with = "crate::agent::agent_id::schema")]
    #[specta(type = String)]
    pub id: String,
    pub text: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "The reply to a Steer: `waiting` is true when the Agent was busy and the text was queued as the Message `message`, written when it is idle; `text` then names the Status that holds it (`working`, `needs-you`, `blocked` or `starting`) and says the text is queued."
)]
pub struct PromptReply {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    pub waiting: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    pub message: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    pub text: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "AX11208c: the reply to a Stop; `already_ended` is present, naming the Agent and its last Status Kind, when the Agent had ended before the call."
)]
pub struct StopReply {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    pub already_ended: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "A Signal for an Agent (a Claude Code hook payload); `report` (MC20) `<agent>:<seq>` is idempotent;\n`<agent>:<seq>+` is a Signal the Spool could not take: the Daemon holds it and applies it after report `<seq>` (A8473p)."
)]
pub struct SignalParams {
    #[serde(deserialize_with = "crate::agent::agent_id::deserialize")]
    #[schemars(schema_with = "crate::agent::agent_id::schema")]
    #[specta(type = String)]
    pub id: String,
    #[specta(type = String)]
    pub attempt: Ordinal,
    #[specta(type = std::collections::BTreeMap<String, specta_typescript::Unknown>)]
    pub payload: Value,
    #[specta(optional)]
    pub report: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "What `agent.signal` answers when it has something to say (otherwise `null`): `drop` tells the\nhook to exit 2, which blocks a prompt that repeats Messages already delivered (B39)."
)]
pub struct SignalOutcome {
    pub drop: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "U2773c: the Order read with an editor's original Project and exact node id.\nA null Order captures the absence of an Order; it is not an unconditional write."
)]
pub struct CapturedOrder {
    pub order: Option<Order>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "O4, U2773c: replace the Order of Agent or Door `id`.\nWith `captured`, compare and replace atomically at execution. A mismatch is CONFLICT; a removed id is NOT_FOUND.\nOmit `captured` for an unconditional write."
)]
pub struct SetOrderParams {
    #[serde(deserialize_with = "crate::agent::agent_id::deserialize")]
    #[schemars(schema_with = "crate::agent::agent_id::schema")]
    #[specta(type = String)]
    pub id: String,
    #[schemars(schema_with = "set_order_schema")]
    pub order: Order,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = CapturedOrder)]
    pub captured: Option<CapturedOrder>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "U5690c: collect exact identities, deduplicated in pre-action Rail order.\nThe Group is placed before the first affected branch at the nearest unselected\ncommon ancestor. Siblings use the first selected sibling's position."
)]
pub struct GroupParams {
    pub ids: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "Re-parent and position a node. `parent: None` moves it to the root.")]
pub struct MoveParams {
    #[serde(deserialize_with = "crate::agent::agent_id::deserialize")]
    #[schemars(schema_with = "crate::agent::agent_id::schema")]
    #[specta(type = String)]
    pub id: String,
    pub parent: Option<String>,
    pub index: u32,
}

pub const MODE_PROMPT_MAX: usize = 4000;

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "A4452c: the user's saved prompt for a root Agent Mode; `None` or blank clears it."
)]
pub struct ModePromptParams {
    #[serde(deserialize_with = "crate::agent::agent_id::deserialize")]
    #[schemars(schema_with = "crate::agent::agent_id::schema")]
    #[specta(type = String)]
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = String)]
    pub prompt: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "A5214b: `agent.saveAsMode`, the Mode's name.")]
pub struct SaveAsModeParams {
    #[serde(deserialize_with = "crate::agent::agent_id::deserialize")]
    #[schemars(schema_with = "crate::agent::agent_id::schema")]
    #[specta(type = String)]
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
pub struct RenameParams {
    #[serde(deserialize_with = "crate::agent::agent_id::deserialize")]
    #[schemars(schema_with = "crate::agent::agent_id::schema")]
    #[specta(type = String)]
    pub id: String,
    pub name: String,
}

pub const STOPPED_LABEL: &str = "stopped";

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
pub struct RegenerateNameParams {
    #[serde(deserialize_with = "crate::agent::agent_id::deserialize")]
    #[schemars(schema_with = "crate::agent::agent_id::schema")]
    #[specta(type = String)]
    pub id: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(description = "A8473e: who ended a run.")]
pub enum EndedBy {
    UserStop,
    AgentExit,
    Guard,
    HostDied,
    #[schemars(description = "SAC1: the App quit or updated, and the Daemon stopped the program.")]
    AppQuit,
    #[schemars(description = "SAC1: the Daemon restarted and stopped the program.")]
    DaemonRestart,
    #[schemars(
        description = "ASL5: the Daemon ended a quiet Agent's program and kept its conversation; the Agent has not finished."
    )]
    #[serde(alias = "idle")]
    Asleep,
    #[schemars(description = "M13382: a cause this build does not list.")]
    #[serde(other)]
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "A8473e: the cause an Attempt's end record names. `exit_code` is Claude Code's, for\n`agent_exit`; `cause` says why a start that never completed was ended."
)]
pub struct RunEnd {
    pub ended_by: EndedBy,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = Option<i32>)]
    pub exit_code: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = Option<String>)]
    pub cause: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "`ended` records an Attempt ending even when its final Kind is error; `end` names its cause."
)]
pub struct StatusEvent {
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[specta(optional, type = bool)]
    pub ended: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = Option<RunEnd>)]
    pub end: Option<RunEnd>,
    pub id: String,
    #[specta(type = String)]
    pub attempt: Ordinal,
    #[specta(type = String)]
    pub status_revision: Ordinal,
    pub status: Status,
}

#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "kebab-case")]
#[schemars(description = "U3780a: where a tool call stands.")]
pub enum ToolCallState {
    Running,
    Done,
    Failed,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "U3780a: an Agent's current or last tool call, bounded and free of terminal escapes. `summary`,\n`arguments` and `result` are plain text; a cut one ends with a mark."
)]
pub struct ToolCall {
    pub tool: String,
    #[schemars(
        description = "One line: the command, file, pattern or query; absent for a tool with none."
    )]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = String)]
    pub summary: Option<String>,
    pub arguments: String,
    #[schemars(description = "Absent while the call runs.")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = String)]
    pub result: Option<String>,
    pub state: ToolCallState,
    #[schemars(description = "When the call started, in milliseconds since the epoch.")]
    #[specta(type = specta_typescript::Number)]
    pub started: i64,
    #[schemars(description = "The final duration in milliseconds; absent while the call runs.")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = specta_typescript::Number)]
    pub duration_ms: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "The `agent.toolCall` event: Agent `id` now holds `call`.")]
pub struct ToolCallEvent {
    pub id: String,
    pub call: ToolCall,
}

#[derive(Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "The optional first prompt and role an Agent's spawn gave, returned by agent.spawnPrompt."
)]
pub struct SpawnPrompt {
    pub prompt: Option<String>,
    #[schemars(
        description = "DCL9: the role the spawning Agent gave; absent for the user's own Agents."
    )]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = SpawnRole)]
    pub role: Option<SpawnRole>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(
    description = "HU34: one `/` command or skill of an Agent's Claude Code session, as `agent.commands` lists it."
)]
pub struct SessionCommand {
    pub name: String,
    pub description: String,
    pub argument_hint: String,
    #[serde(default)]
    pub aliases: Vec<String>,
    #[serde(default)]
    pub builtin: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "HU34: what `agent.commands` returns; empty when the Agent's Adapter offers none."
)]
pub struct SessionCommands {
    pub commands: Vec<SessionCommand>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "lowercase")]
#[schemars(description = "U5531a: presentation only; never changes execution or Home.")]
pub enum RailVisibility {
    #[default]
    Shown,
    Internal,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
pub struct SetVisibilityParams {
    #[serde(deserialize_with = "crate::agent::agent_id::deserialize")]
    #[schemars(schema_with = "crate::agent::agent_id::schema")]
    #[specta(type = String)]
    pub id: String,
    pub visibility: RailVisibility,
}
