//! Agents and the Rail: the tree of Workstreams, Agents and Terminals.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use specta::Type;

use crate::{Error, common::Status};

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
pub use alert::{AlertLevel, SetAlertLevelParams};
mod card_ask;
pub use card_ask::{CardAsk, CardAskState};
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
    AgentNode, DoorFacts, ExtensionNode, ExtensionState, NodeBase, Place, RailNode, Role,
    WorkstreamNode,
};
mod worktree_facts;
pub use worktree_facts::*;
mod launch;
pub use launch::{
    CallItADayParams, CalledItADay, CheckReportParams, CreateModeParams, CreateWorkstreamParams,
    DayEnded, Extras, ExtrasAddParams, HandoffParams, LaunchParams, ModeRestartParams,
    PermissionMode, PickUpFailure, PickUpParams, PickUpResult, PickedUp, Pin, PinCheck,
    PinCheckKind, SpawnParams, SpawnRole, StartAttribution, StartDoorParams,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum NodeKind {
    Group,
    Workstream,
    Agent,
    Extension,
}
/// The git worktree Provisioning made for a node's Agent (G2, `scenarios/worktrees.md`).
/// `base` is the branch that was checked out in the Project when it was made.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
pub struct Worktree {
    pub path: String,
    pub branch: String,
    pub base: String,
    /// G11: the user's own git worktree the Agent started in; nothing deletes its branch or files.
    pub adopted: bool,
}
/// G10: one git worktree of the Project's repository the user may pick for `agent.adopt`.
/// `refusal` is `None` or the first failing name.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
pub struct Adoptable {
    pub path: String,
    pub branch: Option<String>,
    pub ahead: u32,
    pub dirty: bool,
    /// G15: the files `git diff --stat` reports against the Base, untracked ones not counted.
    pub changed: u32,
    pub refusal: Option<String>,
}
/// G10: the user's pick; `branch` is the branch the row showed.
#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
pub struct AdoptParams {
    pub path: String,
    pub branch: String,
    /// G10: the launch fields of `agent.spawn`; the App's pick sends none.
    #[serde(flatten)]
    pub launch: LaunchParams,
}
/// A34: what a Workstream's removal took off the Rail, the Todos and the Pads.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum RemovalKind {
    Agent,
    Todo,
    Pad,
}
/// A34: why a Workstream's removal kept an item at the Project root.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum KeptReason {
    Running,
    Dirty,
    Ahead,
    Open,
}
/// A34: one item `rail.remove` of a Workstream deleted.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
pub struct RemovedItem {
    pub id: String,
    pub kind: RemovalKind,
    pub name: String,
}

/// A34: one item `rail.remove` of a Workstream moved to the Project root.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
pub struct KeptItem {
    pub id: String,
    pub kind: RemovalKind,
    pub name: String,
    pub reason: KeptReason,
}

/// A34: what `rail.remove` of a Workstream returns.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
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

/// Which contents the user chose to remove from a Workstream.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum RemoveScope {
    #[default]
    This,
    All,
}

/// A client's retry key for the deletion ledger (R30, P9a, T6a): 1 to 256 bytes, refused at parse.
/// Rail removal still checks 96 bytes of it until the agents slice.
pub type OperationKey = crate::Text<256, { crate::text::NONEMPTY }>;

/// A client key requests data-only removal; omission keeps irreversible removal's consent path.
#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
pub struct RemoveParams {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    pub scope: Option<RemoveScope>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    pub operation: Option<OperationKey>,
}

/// Captured selection; every target uses its default removal scope. A key requests data-only retention.
#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
pub struct RemoveSelectionParams {
    pub ids: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    pub operation: Option<OperationKey>,
}

/// Authority is retained by the Project, never supplied as a replacement graph.
#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
pub struct DeletionParams {
    pub project: String,
    pub operation: String,
}

/// Reapply only the retained restored boundary. Read `restoration` from the successful
/// restore/deletion receipt; retry the same request after an unknown reply. Conflicting
/// placement, identity or authority refuses atomically and leaves the source retryable.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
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

/// What `agent.worktreeState` returns (G3): commits only the branch has, commits only the Base
/// has, and whether the Worktree has a staged, unstaged or untracked change outside `.roundup/`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
pub struct WorktreeState {
    pub ahead: u32,
    pub behind: u32,
    pub dirty: bool,
    /// LR8672b: the changed files the Base's remote already holds; `dirty` leaves them out.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[specta(optional, type = Vec<String>)]
    pub landed: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = WorktreeCi)]
    pub ci: Option<WorktreeCi>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = WorktreePr)]
    pub pr: Option<WorktreePr>,
    /// U7371b: the branch's commits are all in the Base or its upstream. Omitted otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = bool)]
    pub integrated: Option<bool>,
    // NR10: the required checks of `pr`, bound to its repository and head.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = WorktreeEvidence)]
    pub evidence: Option<WorktreeEvidence>,
}

/// OC8788a: the Worktree state of one Agent, sent when it changes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
pub struct WorktreeStateEvent {
    pub id: String,
    pub state: WorktreeState,
}

/// What `agent.land` returns (G4): the commit the Base points at after Landing.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
pub struct Landed {
    pub base: String,
}

/// O1: what an Agent or a Door holds before it works, exactly one of a Work order (the ask and
/// what it must not do) or a Clarification order (the open question that comes first).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum Order {
    Work {
        /// O14: the short name of the order; absent from an old caller's JSON.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[specta(optional, type = String)]
        title: Option<String>,
        ask: String,
        /// O7: how the Agent knows it is done; absent from an old caller's JSON.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[specta(optional, type = String)]
        done: Option<String>,
        limits: Vec<String>,
    },
    Clarification {
        question: String,
    },
}

impl Order {
    /// O2: what an Agent spawned with only a `prompt` holds.
    pub fn work(ask: &str) -> Self {
        Self::Work {
            title: None,
            ask: ask.to_owned(),
            done: None,
            limits: Vec::new(),
        }
    }

    pub fn clarification(question: &str) -> Self {
        Self::Clarification {
            question: question.to_owned(),
        }
    }

    /// O1's shape: the ask or question, a present done condition and every limit, non-empty after
    /// trimming.
    pub fn validate(&self) -> Result<(), Error> {
        match self {
            Self::Work {
                title,
                ask,
                done,
                limits,
            } => {
                if ask.trim().is_empty() {
                    return Err(Error::EmptyOrderAsk);
                }
                if title
                    .as_deref()
                    .is_some_and(|title| title.trim().is_empty())
                {
                    return Err(Error::EmptyOrderTitle);
                }
                if done.as_deref().is_some_and(|done| done.trim().is_empty()) {
                    return Err(Error::EmptyOrderDone);
                }
                if limits.iter().any(|limit| limit.trim().is_empty()) {
                    return Err(Error::EmptyOrderLimit);
                }
            }
            Self::Clarification { question } => {
                if question.trim().is_empty() {
                    return Err(Error::EmptyOrderQuestion);
                }
            }
        }
        Ok(())
    }

    /// O7: `validate` for an explicit order of a spawn, a Workstream or `agent.setOrder`, which
    /// also holds the ask to `ASK_CAP` characters.
    pub fn validate_explicit(&self) -> Result<(), Error> {
        self.validate()?;
        if let Self::Work { title, ask, .. } = self {
            if ask.trim().chars().count() > ASK_CAP {
                return Err(Error::OrderAskTooLong);
            }
            if title
                .as_deref()
                .is_some_and(|title| title.split_whitespace().count() > TITLE_CAP)
            {
                return Err(Error::OrderTitleTooLong);
            }
        }
        Ok(())
    }
}

/// O7: the longest `ask` of an explicit order, in Unicode scalar values after trimming.
pub const ASK_CAP: usize = 200;

/// O14: the most words of a Work order's `title`, split on whitespace.
pub const TITLE_CAP: usize = 6;

/// U6248b: where an Agent's resume stands. `at` is when, in milliseconds since the Unix epoch, the
/// next resume is sent; `None` once the third was sent, when the row offers Resume.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
pub struct ResumeWait {
    #[specta(type = Option<specta_typescript::Number>)]
    pub at: Option<i64>,
}

/// A2681a: display data from a closed Agent's saved conversation, never authority.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
pub struct ConversationOverview {
    pub program: String,
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = String)]
    pub name: Option<String>,
    /// Input tokens occupying the last reply's context window; excludes generated output.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = specta_typescript::Number)]
    pub used: Option<u64>,
    /// Model context capacity in tokens; absent for an unrecognized model id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = specta_typescript::Number)]
    pub limit: Option<u64>,
    /// A2681d: what Claude Code itself measured fills `used`, in display order; absent when it
    /// wrote no usable split.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = Vec<ContextPart>)]
    pub context_parts: Option<Vec<ContextPart>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = ConversationCard)]
    pub card: Option<ConversationCard>,
    /// TR8929e: when, in seconds since the Unix epoch, the Daemon read the transcript this copy comes from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = specta_typescript::Number)]
    pub read_at: Option<u64>,
}

/// A2681d: one measured part of the context.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
pub struct ContextPart {
    pub kind: ContextPartKind,
    #[specta(type = specta_typescript::Number)]
    pub tokens: u64,
}

/// A2681d: `Other` is the remainder of `used` no measured part accounts for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum ContextPartKind {
    System,
    Tools,
    Files,
    Conversation,
    Other,
}

/// A2681c: the available parts of the conversation's latest card.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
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

/// B51: the outcome of checking an Agent's Claude inbox: `ok`, `missing` (absent or not writable)
/// or `mismatch` (present, listing a messaging protocol the adapter does not speak).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Inbox {
    Ok,
    Missing,
    Mismatch,
}

/// F5: one process found by name under a Door, by its pid and the command line `ps` printed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
pub struct Stray {
    pub pid: u32,
    pub command: String,
}

/// The `agent.stray` event: the Door `id` now holds exactly `stray`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
pub struct StrayEvent {
    pub id: String,
    pub stray: Vec<Stray>,
}

/// E6: `pending` from the start, `up` once `agent.channelUp` arrived, `missing` when it had not
/// within the Daemon's deadline.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Channel {
    Pending,
    Up,
    Missing,
}

/// The `agent.channel` event: Agent `id`'s Channel changed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
pub struct ChannelEvent {
    pub id: String,
    pub channel: Channel,
}

/// What `agent.brief` returns (E3): the text `rup context` prints, verbatim.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
pub struct Brief {
    pub stdout: String,
}

/// A31: one Skill a Door can call, by the name the user types after `/`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
pub struct Skill {
    pub name: String,
    /// One line of at most 160 characters; empty when the Skill has none.
    pub description: String,
}

/// What `agent.skills` returns (A31), sorted by `name`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
pub struct Skills {
    pub skills: Vec<Skill>,
}

/// The node an Agent sits under: a Workstream with no running Door, or an Agent (a Door or the Agent that started it).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum ParentNode {
    Group,
    Agent,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
pub struct ContextSelf {
    pub id: String,
    pub name: String,
    pub status: Status,
    /// O4: the Agent's own order; `None` for a Terminal.
    pub order: Option<Order>,
    /// A8645g: what the parent wrote for this Agent's task at its spawn; absent when it has none.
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

/// Who a Message for help goes to: a Door's id, or the user's Actor id.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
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

/// B41, B56a: ask to be woken when the named Agents finish, or after a deadline.
#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
pub struct WakeParams {
    /// The Agents to wait on, one to twenty, none of them yourself.
    pub ids: Vec<String>,
    /// Wake when the first of them finishes; the default is when every one has.
    #[serde(default)]
    #[specta(optional, type = bool)]
    pub any: Option<bool>,
    /// Minutes until the request fires as a deadline if unfinished, 1 to 1440; default 60.
    #[serde(default)]
    #[specta(optional, type = u32)]
    pub within: Option<u32>,
}

/// What `agent.wake` returns (B41, B48): the request's number, whether it already fired, and,
/// when it did not, why the request waits.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
pub struct Woken {
    pub id: u32,
    pub fired: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = String)]
    pub why: Option<String>,
}

/// What `agent.context` returns (E2).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
pub struct Context {
    #[serde(rename = "self")]
    pub this: ContextSelf,
    pub parent: Option<ContextParent>,
    pub ask: ContextAsk,
    pub peers: Vec<ContextPeer>,
    pub todos: Vec<ContextTodo>,
}

/// A37: change the Model and Effort of one Agent, running or not.
#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
pub struct SetModelParams {
    pub id: String,
    /// An id from `models.list`, or `None` for the Project's.
    pub model: Option<String>,
    pub effort: Option<String>,
    /// Must be `true`: the user has been told the Agent re-reads its conversation on the new Model.
    pub confirmed: bool,
}

/// X11: start `command` in a Run owned by Agent `id`; `cwd` defaults to its Worktree, else its cwd.
#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
pub struct RunParams {
    /// U4590: initial PTY columns; absent keeps the hostless 80-column default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = u16)]
    pub cols: Option<u16>,
    /// U4590: initial PTY rows; absent keeps the hostless 24-row default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = u16)]
    pub rows: Option<u16>,

    pub id: String,
    pub command: Vec<String>,
    #[serde(default)]
    #[specta(optional, type = String)]
    pub cwd: Option<String>,
}

/// U7889c: run one of `id`'s printed commands in a shell the Agent owns.
#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
pub struct RunPrintedParams {
    pub id: String,
    pub command: String,
}

/// What `agent.worktreeState` takes: the Agent, and whether the Daemon runs git whatever moved
/// since its last read (RWM1b). Removal sets it.
#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorktreeStateParams {
    pub id: String,
    #[serde(default)]
    #[specta(optional)]
    pub fresh: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
pub struct NodeId {
    pub id: String,
}

/// Permission prompt selection for the next Attempt.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum ResumeMode {
    #[default]
    Normal,
    Yolo,
}

/// Exact retained content, independent of the mutable current Order.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Instruction {
    Order { order: Order },
    Message { message: u32, text: String },
}

/// A never-reused revision in its Project, attributed to the original Rail identities.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
pub struct InstructionRevision {
    pub revision: String,
    pub agent: String,
    pub workstream: Option<String>,
    #[serde(flatten)]
    pub instruction: Instruction,
}

/// Delivery facts do not establish completion, acceptance or verification of work.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum InstructionState {
    Prepared,
    Uncertain,
    Submitted,
    Refused,
}

/// Exact text at delivery admission, bound to its original Attempt and revision.
/// Prepared has not entered the writer; uncertain never authorizes blind replay.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
pub struct InstructionDelivery {
    pub id: String,
    pub revision: String,
    pub attempt: String,
    pub text: String,
    pub state: InstructionState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = String)]
    pub cause: Option<String>,
}

/// Read-only instruction history. Home follows placement; attribution never follows names.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
pub struct Instructions {
    pub project: String,
    pub home: Option<String>,
    pub current: Option<String>,
    pub revisions: Vec<InstructionRevision>,
    pub deliveries: Vec<InstructionDelivery>,
}

/// Omission retains exited-Agent-only resume; an explicit mode also restarts a running target.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type, JsonSchema)]
pub struct ResumeParams {
    /// U3801: only the user selects permissions for this launch; omission keeps vendor defaults.
    #[serde(
        default,
        rename = "permissionMode",
        skip_serializing_if = "Option::is_none"
    )]
    #[specta(optional, type = PermissionMode)]
    #[schemars(skip)]
    pub permission_mode: Option<PermissionMode>,

    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = ResumeMode)]
    pub mode: Option<ResumeMode>,
}

/// A Steer: `text` sent to the running Agent `id` as its next prompt (H11).
#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
pub struct PromptParams {
    pub id: String,
    pub text: String,
}

/// A Signal for an Agent (a Claude Code hook payload); `report` (MC20) `<agent>:<seq>` is idempotent.
#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
pub struct SignalParams {
    pub id: String,
    #[specta(type = String)]
    pub attempt: Ordinal,
    #[specta(type = std::collections::BTreeMap<String, specta_typescript::Unknown>)]
    pub payload: Value,
    #[specta(optional)]
    pub report: Option<String>,
}

/// What `agent.signal` answers when it has something to say (otherwise `null`): `drop` tells the
/// hook to exit 2, which blocks a prompt that repeats Messages already delivered (B39).
#[derive(Clone, Debug, Default, Serialize, Deserialize, Type, JsonSchema)]
pub struct SignalOutcome {
    pub drop: bool,
}

/// U2773c: the Order read with an editor's original Project and exact node id.
/// A null Order captures the absence of an Order; it is not an unconditional write.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
pub struct CapturedOrder {
    pub order: Option<Order>,
}

/// O4, U2773c: replace the Order of Agent or Door `id`.
/// With `captured`, compare and replace atomically at execution. A mismatch is CONFLICT; a removed id is NOT_FOUND.
/// Omit `captured` for an unconditional write.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
pub struct SetOrderParams {
    pub id: String,
    pub order: Order,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = CapturedOrder)]
    pub captured: Option<CapturedOrder>,
}

/// U5690c: collect exact identities, deduplicated in pre-action Rail order.
/// The Group is placed before the first affected branch at the nearest unselected
/// common ancestor. Siblings use the first selected sibling's position.
#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
pub struct GroupParams {
    pub ids: Vec<String>,
}

/// Re-parent and position a node. `parent: None` moves it to the root.
#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
pub struct MoveParams {
    pub id: String,
    pub parent: Option<String>,
    pub index: u32,
}

/// A4452c: the longest saved prompt a Mode holds, in characters.
pub const MODE_PROMPT_MAX: usize = 4000;

/// A4452c: the user's saved prompt for a root Agent Mode; `None` or blank clears it.
#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
pub struct ModePromptParams {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = String)]
    pub prompt: Option<String>,
}

/// A5214b: `agent.saveAsMode`, the Mode's name.
#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
pub struct SaveAsModeParams {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
pub struct RenameParams {
    pub id: String,
    pub name: String,
}

/// ISE8838c: the Status label of a Job whose session the Daemon ended after ten idle minutes.
pub const IDLE_END_LABEL: &str = "exited by signal: ended by idleness";

/// A8473e: who ended a run.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum EndedBy {
    UserStop,
    AgentExit,
    Guard,
    HostDied,
    /// ISE8838a: the Daemon ended a reported Job's session after ten idle minutes.
    Idle,
}

/// A8473e: the cause an Attempt's end record names. `exit_code` is Claude Code's, for
/// `agent_exit`; `cause` says why a start that never completed was ended.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
pub struct RunEnd {
    pub ended_by: EndedBy,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = Option<i32>)]
    pub exit_code: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = Option<String>)]
    pub cause: Option<String>,
}

/// `ended` records an Attempt ending even when its final Kind is error; `end` names its cause.
#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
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

/// U3780a: where a tool call stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum ToolCallState {
    Running,
    Done,
    Failed,
}

/// U3780a: an Agent's current or last tool call, bounded and free of terminal escapes. `summary`,
/// `arguments` and `result` are plain text; a cut one ends with a mark.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
pub struct ToolCall {
    pub tool: String,
    /// One line: the command, file, pattern or query; absent for a tool with none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = String)]
    pub summary: Option<String>,
    pub arguments: String,
    /// Absent while the call runs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = String)]
    pub result: Option<String>,
    pub state: ToolCallState,
    /// When the call started, in milliseconds since the epoch.
    #[specta(type = specta_typescript::Number)]
    pub started: i64,
    /// The final duration in milliseconds; absent while the call runs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = specta_typescript::Number)]
    pub duration_ms: Option<u64>,
}

/// The `agent.toolCall` event: Agent `id` now holds `call`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
pub struct ToolCallEvent {
    pub id: String,
    pub call: ToolCall,
}

/// The optional first prompt and role an Agent's spawn gave, returned by agent.spawnPrompt.
#[derive(Serialize, Deserialize, Type, JsonSchema)]
pub struct SpawnPrompt {
    pub prompt: Option<String>,
    /// DCL9: the role the spawning Agent gave; absent for the user's own Agents.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = SpawnRole)]
    pub role: Option<SpawnRole>,
}

/// HU34: one `/` command or skill of an Agent's Claude Code session, as `agent.commands` lists it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SessionCommand {
    pub name: String,
    pub description: String,
    pub argument_hint: String,
    #[serde(default)]
    pub aliases: Vec<String>,
    #[serde(default)]
    pub builtin: bool,
}

/// HU34: what `agent.commands` returns; empty when the Agent's Adapter offers none.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
pub struct SessionCommands {
    pub commands: Vec<SessionCommand>,
}

/// U5531a: presentation only; never changes execution or Home.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum RailVisibility {
    #[default]
    Shown,
    Internal,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
pub struct SetVisibilityParams {
    pub id: String,
    pub visibility: RailVisibility,
}
