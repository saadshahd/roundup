use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use specta::Type;

use super::*;
use crate::common::Status;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "RO5: one node of the Rail. The `kind` tag and the fields that kind has are in `role`; a field a\nkind lacks is absent from its JSON."
)]
pub struct RailNode {
    #[serde(flatten)]
    pub base: NodeBase,
    #[serde(flatten)]
    pub role: Role,
}

impl std::ops::Deref for RailNode {
    type Target = NodeBase;
    fn deref(&self) -> &NodeBase {
        &self.base
    }
}

impl std::ops::DerefMut for RailNode {
    fn deref_mut(&mut self) -> &mut NodeBase {
        &mut self.base
    }
}

impl RailNode {
    pub fn ancestors<'a>(&'a self, nodes: &'a [RailNode]) -> impl Iterator<Item = &'a RailNode> {
        self.ancestors_by(|id| nodes.iter().find(|node| node.id == id))
    }

    pub fn ancestors_by<'a>(
        &'a self,
        find: impl Fn(&str) -> Option<&'a RailNode>,
    ) -> impl Iterator<Item = &'a RailNode> {
        let mut seen = std::collections::HashSet::from([self.id.as_str()]);
        let up = move |node: &RailNode| node.parent.as_deref().and_then(&find);
        std::iter::successors(up(self), move |node| up(node))
            .take_while(move |&node| seen.insert(node.id.as_str()))
    }

    pub fn kind(&self) -> NodeKind {
        match self.role {
            Role::Group(_) => NodeKind::Group,
            Role::Workstream(_) => NodeKind::Workstream,
            Role::Agent(_) => NodeKind::Agent,
            Role::Extension(_) => NodeKind::Extension,
        }
    }

    pub fn door(&self) -> Option<&DoorFacts> {
        self.role.door()
    }

    pub fn status(&self) -> Option<&Status> {
        self.door()?.status.as_ref()
    }

    pub fn attempt(&self) -> Option<Ordinal> {
        self.door()?.attempt.clone()
    }

    pub fn is_agent(&self) -> bool {
        match self.kind() {
            NodeKind::Group | NodeKind::Extension => false,
            NodeKind::Agent => true,
            NodeKind::Workstream => self.attempt().is_some(),
        }
    }

    pub fn status_revision(&self) -> Option<Ordinal> {
        self.door()?.status_revision.clone()
    }

    pub fn asleep(&self) -> bool {
        self.door()
            .is_some_and(|door| door.can_resume && door.ended_by == Some(super::EndedBy::Asleep))
    }

    pub fn terminal_id(&self) -> Option<String> {
        self.door()?.terminal_id.clone()
    }

    pub fn worktree(&self) -> Option<Worktree> {
        self.door()?.worktree.clone()
    }

    pub fn work(&self) -> Option<Order> {
        self.door()?.work.clone()
    }

    pub fn model(&self) -> Option<String> {
        self.door()?.model.clone()
    }

    pub fn effort(&self) -> Option<String> {
        self.door()?.effort.clone()
    }

    pub fn engine(&self) -> Option<String> {
        self.door()?.engine.clone()
    }

    pub fn route_reason(&self) -> Option<String> {
        self.door()?.route_reason.clone()
    }

    pub fn channel(&self) -> Option<Channel> {
        self.door()?.channel
    }

    pub fn can_resume(&self) -> bool {
        self.door().is_some_and(|door| door.can_resume)
    }

    pub fn has_conversation(&self) -> bool {
        self.door().is_some_and(|door| door.has_conversation)
    }

    pub fn mode_prompt(&self) -> Option<String> {
        self.agent()?.mode_prompt.clone()
    }

    pub fn machine(&self) -> Option<String> {
        self.agent()?.machine.clone()
    }

    pub fn final_text(&self) -> Option<&FinalText> {
        self.door()?.final_text.as_ref()
    }

    pub fn inbox(&self) -> Option<Inbox> {
        self.door()?.inbox
    }

    pub fn tool_call(&self) -> Option<&ToolCall> {
        self.door()?.tool_call.as_ref()
    }

    pub fn unreachable(&self) -> Option<&str> {
        self.door()?.unreachable.as_deref()
    }

    pub fn resume(&self) -> Option<&ResumeWait> {
        self.door()?.resume.as_ref()
    }

    pub fn overview(&self) -> Option<&ConversationOverview> {
        self.door()?.overview.as_deref()
    }

    pub fn yolo(&self) -> bool {
        self.door().is_some_and(|door| door.yolo)
    }

    pub fn stray(&self) -> &[Stray] {
        self.door().map_or(&[], |door| &door.stray)
    }

    pub fn can_make_workstream(&self) -> bool {
        self.agent().is_some_and(|agent| agent.can_make_workstream)
    }

    pub fn can_continue_here(&self) -> bool {
        self.agent().is_some_and(|agent| agent.can_continue_here)
    }

    pub fn can_save_as_mode(&self) -> bool {
        self.agent().is_some_and(|agent| agent.can_save_as_mode)
    }

    pub fn workstream(&self) -> Option<&WorkstreamNode> {
        match &self.role {
            Role::Workstream(w) => Some(w),
            _ => None,
        }
    }

    pub fn workstream_mut(&mut self) -> Option<&mut WorkstreamNode> {
        match &mut self.role {
            Role::Workstream(w) => Some(w),
            _ => None,
        }
    }

    pub fn auto(&self) -> bool {
        self.workstream().is_some_and(|w| w.auto)
    }

    pub fn agent(&self) -> Option<&AgentNode> {
        match &self.role {
            Role::Agent(a) => Some(a),
            _ => None,
        }
    }

    pub fn door_mut(&mut self) -> Option<&mut DoorFacts> {
        self.role.door_mut()
    }
}

impl Role {
    pub fn door(&self) -> Option<&DoorFacts> {
        match self {
            Role::Group(_) | Role::Extension(_) => None,
            Role::Workstream(w) => Some(&w.door),
            Role::Agent(a) => Some(&a.door),
        }
    }

    pub fn door_mut(&mut self) -> Option<&mut DoorFacts> {
        match self {
            Role::Group(_) | Role::Extension(_) => None,
            Role::Workstream(w) => Some(&mut w.door),
            Role::Agent(a) => Some(&mut a.door),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "RO5: the facts of every kind.")]
pub struct NodeBase {
    pub id: String,
    pub name: String,
    pub parent: Option<String>,
    #[schemars(description = "Position among siblings; lower first.")]
    pub order: u32,
    #[serde(default)]
    #[specta(optional)]
    pub visibility: RailVisibility,
    #[schemars(
        description = "U5501: authoritative per-Agent choice; a Workstream stores its Door choice."
    )]
    #[serde(default)]
    #[specta(optional)]
    pub alert_level: AlertLevel,
    #[schemars(
        description = "RLT1: the user moved this root node into Later; it keeps its subtree, its order and its Agents running."
    )]
    #[serde(default)]
    #[specta(optional)]
    pub later: bool,
    #[schemars(description = "RPA6: when a snooze ends, in ms; `None` outside one with a time.")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = Option<specta_typescript::Number>)]
    pub later_until: Option<i64>,
    #[schemars(description = "RPA6: when the last timed snooze ended, in ms.")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = Option<specta_typescript::Number>)]
    pub returned_at: Option<i64>,
    #[schemars(description = "RPA2: the user put this row away until it works, asks or fails.")]
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[specta(optional)]
    pub settled: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(tag = "kind", rename_all = "kebab-case")]
#[schemars(
    description = "RO5: a node's kind and the facts only that kind has. A Terminal is `terminal_id` on an Agent or a\nDoor, so there is no Terminal variant."
)]
pub enum Role {
    Group(GroupNode),
    Workstream(WorkstreamNode),
    Agent(AgentNode),
    #[schemars(
        description = "EP12: an Extension's Mode, whose centre is its panel; it has no Agent and no Terminal."
    )]
    Extension(ExtensionNode),
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "HU150, HU151: a group's facts. `owner` is the Extension folder whose Agents it holds; the user cannot rename or remove such a group. `short_names` are names that fit the Rail, first the one made at once, then up to three of different lengths; `full_name` is the name the owner passed."
)]
pub struct GroupNode {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = String)]
    pub owner: Option<String>,
    #[serde(default)]
    pub short_names: Vec<String>,
    #[serde(default)]
    pub full_name: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "kebab-case")]
#[schemars(
    description = "EP12, EP14: whether an Extension's process runs; the other states are a supervised\n`service`'s: its start is under way, its wait before a restart, or a start that was refused."
)]
pub enum ExtensionState {
    Running,
    Stopped,
    Starting,
    Restarting,
    Refused,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "EP12: the facts only an Extension's Mode has. They change what the node shows and raise no\nalert, Toast, badge, count or Inbox row."
)]
pub struct ExtensionNode {
    pub state: ExtensionState,
    #[schemars(
        description = "EP14: what supervision reads of a `service`: `Running`, `Restarting in N s, exited (code)`,\n`Stopped by you` or `Refused: cause`."
    )]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    pub supervision: Option<String>,
    #[schemars(description = "Its latest `health` note.")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    pub health: Option<String>,
    #[schemars(description = "Whether it shows a panel now.")]
    pub panel: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "RO5: what an Agent and a Workstream's Door share.")]
pub struct DoorFacts {
    #[schemars(description = "`None` for Terminals.")]
    pub status: Option<Status>,
    #[schemars(description = "Last allocated program attempt; present even after stop or reopen.")]
    #[specta(type = Option<String>)]
    pub attempt: Option<Ordinal>,
    #[schemars(description = "Status transition within the current Attempt; absent after reopen.")]
    #[specta(type = Option<String>)]
    pub status_revision: Option<Ordinal>,
    #[schemars(
        description = "U5483c: only authoritative known-empty final text can permit folding."
    )]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = FinalText)]
    pub final_text: Option<FinalText>,
    #[schemars(description = "The Terminal behind an Agent or Terminal node.")]
    pub terminal_id: Option<String>,
    #[schemars(
        description = "`None` for a Terminal, or when the Project's `worktrees` setting was off."
    )]
    pub worktree: Option<Worktree>,
    #[schemars(
        description = "A22: true only for an exited Agent or Door with saved conversation data (A21) and no\nstart in flight. `false` for a Terminal."
    )]
    pub can_resume: bool,
    #[schemars(
        description = "U7191b: the Daemon holds a saved conversation (A21) for this Agent or Door, running or exited; Restart resumes it. `false` for a Terminal."
    )]
    #[serde(default)]
    pub has_conversation: bool,
    #[schemars(description = "RRA7: the id of the Agent's conversation.")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    pub conversation: Option<String>,
    #[schemars(
        description = "AF14: how many Feedback drafts include a call or note of this Agent; the Rail row shows it with the mark."
    )]
    #[serde(default)]
    pub feedback_drafts: u32,
    #[schemars(
        description = "Permission prompts are off for the last acknowledged Attempt; cleared on reopen."
    )]
    #[serde(default)]
    pub yolo: bool,
    #[schemars(
        description = "E6: whether the Agent's `rup mcp` has reported to the Daemon. `None` for a Workstream that is no Door, a Terminal, and an Agent with no live Terminal."
    )]
    pub channel: Option<Channel>,
    #[schemars(
        description = "O1: the order of an Agent or a Workstream's Door; `None` for a Terminal. Named `work` because `order` is the position among siblings."
    )]
    pub work: Option<Order>,
    #[schemars(
        description = "F5: processes in a Door's Terminal tree that carry a vendor program's name and that the Daemon did not register. Empty for every other node, and for a Door with none."
    )]
    pub stray: Vec<Stray>,
    #[schemars(
        description = "A36: the Model the Agent runs on; `None` passes none. `None` for a Terminal."
    )]
    pub model: Option<String>,
    #[schemars(
        description = "A36: the Effort the Agent runs on; `None` passes none. `None` for a Terminal."
    )]
    pub effort: Option<String>,
    #[schemars(
        description = "AR1: the one line saying why an `auto` start chose this Engine, Model and Effort; absent for a start that named its own and for a Terminal."
    )]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = String)]
    pub route_reason: Option<String>,
    #[schemars(
        description = "U3802: the Engine the Agent or Door runs on; `None` keeps the current Adapter. `None`\nfor a Terminal."
    )]
    pub engine: Option<String>,
    #[schemars(
        description = "B51: whether the Claude inbox a `note` is written to is usable, from the Agent's latest check; absent before the first check and on a Terminal."
    )]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = Inbox)]
    pub inbox: Option<Inbox>,
    #[schemars(
        description = "U3780a: the Agent's current or last tool call; absent until its first."
    )]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = ToolCall)]
    pub tool_call: Option<ToolCall>,
    #[schemars(
        description = "DCL1: why Messages to this Agent, or to a Workstream's Door, have not reached it (`inbox write failed`); absent when none is failing."
    )]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = String)]
    pub unreachable: Option<String>,
    #[schemars(
        description = "R8883b: why the Agent's order or last instruction was never written to its session, once its tries are spent; absent when none is undelivered."
    )]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = String)]
    pub undelivered: Option<String>,
    #[schemars(
        description = "U6248b: the Agent's turn ended on a Claude service error and roundup resumes it; absent when none does."
    )]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = ResumeWait)]
    pub resume: Option<ResumeWait>,
    #[schemars(
        description = "A2681a: available conversation parts, only after the Agent's program exits."
    )]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = ConversationOverview)]
    pub overview: Option<Box<ConversationOverview>>,
    #[schemars(
        description = "A5765e: captured foreign source identity, descriptive only; absent for ordinary Add."
    )]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = StartAttribution)]
    pub start_attribution: Option<StartAttribution>,
    #[schemars(
        description = "U8825a: who ended the Attempt that has ended; absent while it runs or when no end was recorded."
    )]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = EndedBy)]
    pub ended_by: Option<EndedBy>,
    #[schemars(
        description = "ASL16: the ended Terminal whose output an asleep Agent still shows; absent once it is awake or removed, or the Daemon restarted."
    )]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = String)]
    pub kept_terminal: Option<String>,
    #[schemars(
        description = "AW1: what the Agent or Door stays idle for, oldest first; empty for a Terminal and when it waits for nothing."
    )]
    #[serde(default)]
    pub waits: Vec<Wait>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "RO5: a Workstream; its Door's facts stay on it.")]
pub struct WorkstreamNode {
    #[serde(flatten)]
    pub door: DoorFacts,
    #[schemars(
        description = "DCL2: on a Workstream, the most urgent state among its Door and all its descendant Agents;\napart from the Door's own `status`. Absent on every other node."
    )]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = WorkstreamState)]
    pub workstream_state: Option<WorkstreamState>,
    #[schemars(description = "A3308: the Workstream's Auto choice.")]
    #[serde(default)]
    pub auto: bool,
    #[schemars(
        description = "DCL10: on a Workstream, the changes its Door has not received (stored backlog); absent when none."
    )]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = u32)]
    pub waiting: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(tag = "type", rename_all = "kebab-case")]
#[schemars(description = "HU14: a place an Agent runs that is neither this Mac nor a Machine.")]
pub enum Place {
    #[schemars(description = "A GitHub CI run of `repo`, on `branch`.")]
    GithubCi {
        repo: String,
        run: String,
        branch: String,
    },
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "RO5: an Agent.")]
pub struct AgentNode {
    #[serde(flatten)]
    pub door: DoorFacts,
    #[schemars(
        description = "A4452c: the Mode Agent's saved prompt; absent on other nodes and when none is set."
    )]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = String)]
    pub mode_prompt: Option<String>,
    #[schemars(
        description = "MC13: the Machine the Agent runs on; absent on this Mac and on every other node."
    )]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = String)]
    pub machine: Option<String>,
    #[schemars(description = "HU14: where a CI Agent runs; absent is this Mac or a Machine.")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = Place)]
    pub place: Option<Place>,
    #[schemars(
        description = "HU32: on a CI Agent, whether it takes a note while it runs; absent on every other Agent."
    )]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = bool)]
    pub takes_notes: Option<bool>,
    #[schemars(
        description = "A5287: true exactly when `agent.makeWorkstream` would not refuse the node: an Agent with a\nsaved conversation that is no child of a Workstream, running or exited."
    )]
    #[serde(default)]
    pub can_make_workstream: bool,
    #[schemars(
        description = "A5287: true exactly when `agent.saveAsMode` would not refuse the node: an Agent roundup started."
    )]
    #[serde(default)]
    pub can_save_as_mode: bool,
    #[schemars(
        description = "HU33: true exactly when `agent.continueHere` would not refuse the node: a CI Agent of an\nExtension whose \"continue a CI Agent on this Mac\" switch is on in this Project."
    )]
    #[serde(default)]
    pub can_continue_here: bool,
    #[schemars(
        description = "ACT1a: true exactly when `agent.callItADay` would ask this Agent: live, no Door, and not one the call keeps (it needs you, waits on an answer or holds an open job)."
    )]
    #[serde(default)]
    pub can_call_it_a_day: bool,
    #[schemars(
        description = "ACT1e: true exactly when `agent.resume` would find a conversation for this Agent, saved on its row or in the Engine's own store; Skip permissions is switched on only then."
    )]
    #[serde(default)]
    pub can_switch_permissions: bool,
    #[schemars(
        description = "ACT1a, ACT1c: true exactly when a scoped `agent.pickUp` would start this Agent: exited, with a Pickup note and no reported job."
    )]
    #[serde(default)]
    pub can_pick_up: bool,
    #[schemars(
        description = "A10171e: what the PR this Agent owns needs of it (`conflicts`, `behind`, `check failed`); absent when no watched PR of its needs it."
    )]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = PrNeed)]
    pub pr_need: Option<PrNeed>,
    #[schemars(description = "A10171e: the number of the PR `pr_need` names; present with it.")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = u32)]
    pub pr_number: Option<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "kebab-case")]
#[schemars(description = "A10171c: the state of a watched PR that needs its owner.")]
pub enum PrNeed {
    Conflicts,
    Behind,
    CheckFailed,
}
