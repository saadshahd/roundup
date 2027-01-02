use super::Order;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use specta::Type;

#[derive(Clone, Debug, Default, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "G10: the launch fields `agent.spawn` and `agent.adopt` share, so a field one gains reaches both."
)]
pub struct LaunchParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = super::RailVisibility)]
    pub visibility: Option<super::RailVisibility>,
    pub parent: Option<String>,
    #[schemars(schema_with = "super::spawn_order_schema")]
    #[serde(default)]
    #[specta(optional, type = Order)]
    pub order: Option<Order>,
    #[schemars(
        description = "A36, M12: the child's Model, an id; without one the Project's for the Role applies. Any id\n`models.list` offers is accepted."
    )]
    #[serde(default)]
    #[specta(optional)]
    pub model: Option<String>,
    #[schemars(
        description = "A36: the child's Effort, an id from `models.list`. Only the user sets it."
    )]
    #[serde(default)]
    #[specta(optional)]
    #[schemars(skip)]
    pub effort: Option<String>,
    #[schemars(
        description = "ST1: the Claude Code settings, a JSON object of at most 64 KiB that roundup merges with its\nown keys into the Agent's `--settings` file and keeps for every resume. Only the user and\nthe Project's program send it; any other caller's is `FORBIDDEN` (ST4). `rup` reads\n`--settings @file` from a file."
    )]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = std::collections::BTreeMap<String, specta_typescript::Unknown>)]
    pub settings: Option<serde_json::Value>,
    #[schemars(
        description = "SD1: absolute folders the child may use besides its own, each under the system temporary\nfolder or the caller's worktree. They ride the vendor's `--add-dir` (SD2) and are kept for\nevery resume. On Claude Code the launch records each as trusted, but where the vendor still asks,\nthe child stops on a trust prompt only the user can answer (SD6). `rup agent spawn --dir <path>` repeats it."
    )]
    #[serde(default, rename = "extraDirs", skip_serializing_if = "Vec::is_empty")]
    #[specta(optional, type = Vec<String>)]
    pub extra_dirs: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
pub struct SpawnParams {
    #[serde(flatten)]
    pub launch: LaunchParams,
    #[schemars(
        description = "A5765e: immutable source names and identities, supplied only by the target user connection."
    )]
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "StartAttribution::deserialize_present"
    )]
    #[specta(optional, type = StartAttribution)]
    #[schemars(skip)]
    pub start_attribution: Option<StartAttribution>,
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
    #[schemars(
        description = "U3802: an opaque engine id from `models.list`; omission keeps the current Adapter."
    )]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = String)]
    pub engine: Option<String>,

    #[schemars(
        description = "MC13: the Machine the Agent runs on, an ssh name from `machine.list`; absent runs it on this Mac."
    )]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = String)]
    pub machine: Option<String>,
    #[schemars(
        description = "CW4: the folder the child starts in. An Agent that omits it starts the child where it is; the user and Extensions send it."
    )]
    #[serde(default, skip_serializing_if = "String::is_empty")]
    #[specta(optional, type = String)]
    pub cwd: String,
    #[schemars(
        description = "HU8: start the Agent in a roundup Worktree on this branch, whatever the Project's Worktrees\nsetting; a later spawn naming the same branch starts in the same Worktree."
    )]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = SpawnWorktree)]
    pub worktree: Option<SpawnWorktree>,
    pub prompt: Option<String>,
    #[schemars(
        description = "DCL9: an Agent's spawn names the Subagent's role, `job`, `consult` or `mode`; without one\nthe call is refused. The user's own spawn has no role. A `mode` (A7494a) takes `name` and\nthe first `prompt`, no `order`."
    )]
    #[serde(default)]
    #[specta(optional, type = SpawnRole)]
    pub role: Option<SpawnRole>,
    #[schemars(
        description = "A28: the child's Rail name, at most 42 characters; A9 never renames it. Name the child after\nits task. Without one, A9 names it from its first prompt."
    )]
    #[serde(default)]
    #[specta(optional, type = String)]
    pub name: Option<String>,
    #[schemars(
        description = "U6414a: the App sends `true` when `name` is one it supplied, not one the user typed; the\nrow is then not marked as named by the user. Only the user's spawn may say so."
    )]
    #[serde(default, rename = "appNamed", skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = bool)]
    #[schemars(skip)]
    pub app_named: Option<bool>,
    #[schemars(
        description = "LC4: start a scout, which reads and searches only (`Read`, `Grep`, `Glob`, `Bash`) and has\nno skills, plugins or user instructions. Absent is false."
    )]
    #[serde(default)]
    #[specta(optional, type = bool)]
    pub scout: Option<bool>,
    #[schemars(
        description = "LC7: names of skills, plugins and MCP servers of the user's setup that this child needs\nbeyond its Role's start. An unknown name fails the call."
    )]
    #[serde(default)]
    #[specta(optional, type = Extras)]
    pub extras: Option<Extras>,
    #[schemars(
        description = "A8645e: what the parent wrote for the child's task, kept on the child's row as given."
    )]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = Pin)]
    pub pin: Option<Pin>,
    #[schemars(
        description = "HU150: from an Extension that holds `agents.place`, the Todo's group the Agent sits in on the Rail, under that\nExtension's Mode; Agents with one `key` share one. From any other caller it changes nothing."
    )]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = SpawnGroup)]
    pub group: Option<SpawnGroup>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "HU150: the group `agent.spawn` puts an Agent in, by its key and its Rail name."
)]
pub struct SpawnGroup {
    pub key: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "A8645e: the facts a parent's task for a child depends on, copied word for word from the\nparent's moo card, and the approved draft's link. roundup carries it and builds none."
)]
pub struct Pin {
    pub facts: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = String)]
    pub draft: Option<String>,
}

impl Pin {
    pub const MAX_CHARS: usize = 8_000;

    pub fn chars(&self) -> usize {
        self.facts
            .iter()
            .chain(&self.draft)
            .map(|text| text.chars().count())
            .sum()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "lowercase")]
#[schemars(description = "A8646a: a parent's verdict on one pin fact of a child's report.")]
pub enum PinCheckKind {
    Held,
    Drifted,
    Clashed,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "A8646a: the latest verdict on pin fact number `fact` (1-based). `note` is one or two lines,\npresent for `drifted` and `clashed`."
)]
pub struct PinCheck {
    #[serde(deserialize_with = "fact_number")]
    #[specta(type = u32)]
    pub fact: u32,
    pub kind: PinCheckKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = String)]
    pub note: Option<String>,
    #[schemars(
        description = "A8654a: set on a `held` that replaced a `drifted`: that drift is fixed. Absent unless true."
    )]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = bool)]
    pub fixed: Option<bool>,
}

fn fact_number<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<u32, D::Error> {
    let value = <serde_json::Value as Deserialize>::deserialize(deserializer)?;
    Ok(value
        .as_u64()
        .and_then(|number| u32::try_from(number).ok())
        .unwrap_or(0))
}

fn verdicts_required(schema: &mut schemars::Schema) {
    if let Some(required) = schema
        .get_mut("required")
        .and_then(serde_json::Value::as_array_mut)
    {
        required.push("verdicts".into());
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    transform = verdicts_required,
    description = "A8646a: `agent.checkReport`, a parent's verdicts on the pin facts of child `agent`'s report.\nAny subset of the facts may be named. `drifted` sends the child one note."
)]
pub struct CheckReportParams {
    #[serde(deserialize_with = "crate::agent::agent_id::deserialize")]
    #[schemars(schema_with = "crate::agent::agent_id::schema")]
    #[specta(type = String)]
    pub agent: String,
    #[serde(default)]
    #[schemars(
        description = "Required. One `{fact, kind, note?}` entry per pin fact you judge, for example `{\"fact\":1,\"kind\":\"held\"}`. An empty list is refused."
    )]
    pub verdicts: Vec<PinCheck>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "HU8: the Worktree an `agent.spawn` asks for.")]
pub struct SpawnWorktree {
    pub branch: String,
    #[schemars(
        description = "SWB11068a: the branch or ref a new `branch` is cut from. Without one the Project's default\nbranch (the remote's, else the local one), never the caller's checked-out branch. Ignored when\n`branch` already exists."
    )]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = String)]
    pub base: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "lowercase")]
#[schemars(
    description = "DCL9: what a Subagent is for. A Job owns one bounded outcome and ends with a report; a Consult\nanswers questions and rests when idle; a Mode (A7494a) is an Agent with a saved first prompt\nthat nests under its starter and asks the user."
)]
pub enum SpawnRole {
    Job,
    Consult,
    Mode,
}

impl SpawnRole {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Job => "job",
            Self::Consult => "consult",
            Self::Mode => "mode",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
pub struct CreateWorkstreamParams {
    #[schemars(
        description = "A5765e: only the target user connection may supply source attribution."
    )]
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "StartAttribution::deserialize_present"
    )]
    #[specta(optional, type = StartAttribution)]
    #[schemars(skip)]
    pub start_attribution: Option<StartAttribution>,
    pub name: String,
    pub parent: Option<String>,
    #[schemars(schema_with = "super::workstream_order_schema")]
    #[serde(default)]
    #[specta(optional, type = Order)]
    pub order: Option<Order>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "A user-created Mode: a root Agent whose first prompt is saved for later restarts."
)]
pub struct CreateModeParams {
    #[schemars(
        description = "A5765e: only the target user connection may supply source attribution."
    )]
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "StartAttribution::deserialize_present"
    )]
    #[specta(optional, type = StartAttribution)]
    #[schemars(skip)]
    pub start_attribution: Option<StartAttribution>,
    pub name: String,
    pub prompt: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Type, JsonSchema)]
#[schemars(
    description = "LC7: names by kind. As a call's parameter, the extras to add; as the result of `agent.extras`,\nthe names that exist."
)]
pub struct Extras {
    #[serde(default)]
    pub skills: Vec<String>,
    #[serde(default)]
    pub plugins: Vec<String>,
    #[serde(default)]
    pub mcp: Vec<String>,
}

#[derive(Deserialize)]
struct ExtrasShape {
    #[serde(default)]
    skills: Vec<String>,
    #[serde(default)]
    plugins: Vec<String>,
    #[serde(default)]
    mcp: Vec<String>,
}

impl<'de> Deserialize<'de> for Extras {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        use serde::de::{Error, MapAccess, Visitor, value::MapAccessDeserializer};

        struct ExtrasVisitor;

        fn shape<E: Error>(found: &str) -> E {
            E::custom(format!(
                "extras takes an object such as {{\"mcp\":[\"atlassian\"]}}, with skills, plugins and mcp each a list of names, not {found}"
            ))
        }

        impl<'de> Visitor<'de> for ExtrasVisitor {
            type Value = Extras;

            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("an object of skills, plugins and mcp name lists")
            }

            fn visit_str<E: Error>(self, _: &str) -> Result<Extras, E> {
                Err(shape("a string"))
            }

            fn visit_seq<A: serde::de::SeqAccess<'de>>(self, _: A) -> Result<Extras, A::Error> {
                Err(shape("a list"))
            }

            fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<Extras, A::Error> {
                let raw = ExtrasShape::deserialize(MapAccessDeserializer::new(map))?;
                Ok(Extras {
                    skills: raw.skills,
                    plugins: raw.plugins,
                    mcp: raw.mcp,
                })
            }
        }

        deserializer.deserialize_any(ExtrasVisitor)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "LC8: add `extras` to a running child, which is relaunched with `--resume`."
)]
pub struct ExtrasAddParams {
    #[serde(deserialize_with = "crate::agent::agent_id::deserialize")]
    #[schemars(schema_with = "crate::agent::agent_id::schema")]
    #[specta(type = String)]
    pub id: String,
    pub extras: Extras,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "A36: `rail.startDoor`, with the Door's own Model and Effort when the caller sets them."
)]
pub struct StartDoorParams {
    #[schemars(
        description = "A5765: exact first prompt for a fresh Door; omission retains the normal order."
    )]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = String)]
    #[schemars(skip)]
    pub prompt: Option<String>,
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
    #[schemars(
        description = "U3802: an opaque engine id from `models.list`; omission keeps the current Adapter."
    )]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = String)]
    pub engine: Option<String>,

    #[serde(deserialize_with = "crate::agent::agent_id::deserialize")]
    #[schemars(schema_with = "crate::agent::agent_id::schema")]
    #[specta(type = String)]
    pub id: String,
    #[serde(default)]
    #[specta(optional, type = String)]
    pub model: Option<String>,
    #[serde(default)]
    #[specta(optional, type = String)]
    pub effort: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(
    description = "U3801: the user's permission choice for one normal launch. YOLO ignores it."
)]
pub enum PermissionMode {
    Default,
    AcceptEdits,
    Plan,
    Auto,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(
    description = "A5765e: descriptive source identity captured at creation; never a target-local Actor or authority."
)]
pub struct StartAttribution {
    pub project: String,
    pub agent: String,
    pub project_name: String,
    pub agent_name: String,
}

impl StartAttribution {
    pub(super) fn deserialize_present<'de, D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Option<Self>, D::Error> {
        Self::deserialize(deserializer).map(Some)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "H7200a: a settled Work order and the Pad holding the builder's detail; the Agent that sends it\nis the one handed off."
)]
pub struct HandoffParams {
    #[schemars(schema_with = "super::handoff_order_schema")]
    pub order: Order,
    #[schemars(
        description = "The name of the Pad the builder reads for the detail the order leaves out."
    )]
    pub pad: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "PU2, PU4: the exited Agent `id` to start afresh from its pickup note, or every such Agent\nunder `scope`, a Workstream's id or `\"project\"`. PU13: with `engine`, a Door `id` starts afresh on that Engine."
)]
pub struct PickUpParams {
    #[serde(default)]
    pub id: Option<String>,
    #[serde(default)]
    pub scope: Option<String>,
    #[serde(default)]
    pub engine: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "PU4: an Agent a scope's pickup could not start, and why.")]
pub struct PickUpFailure {
    pub id: String,
    pub error: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "PU4: what one pickup of a scope started and what failed.")]
pub struct PickedUp {
    pub started: Vec<super::RailNode>,
    pub failed: Vec<PickUpFailure>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[serde(untagged)]
#[schemars(description = "PU2 answers with the one Agent started, PU4 with the scope's outcome.")]
pub enum PickUpResult {
    One(Box<super::RailNode>),
    Many(PickedUp),
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "PU3: the Workstream's id, or `\"project\"`, whose live Agents write their notes and stop."
)]
pub struct CallItADayParams {
    pub scope: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "PU3: the Agents the call asked for their notes.")]
pub struct CalledItADay {
    pub asked: Vec<String>,
    #[schemars(description = "SW11629c: the Agents the call left alone, each with its reason.")]
    #[serde(default)]
    pub kept: Vec<DayKept>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "SW11629c: an Agent a call it a day did not ask and why.")]
pub struct DayKept {
    pub id: String,
    pub reason: crate::workstream::ClearRefusal,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "PU3: the Agents a call it a day stopped once their notes were written, and those that wrote\nnone in time and keep running."
)]
pub struct DayEnded {
    pub stopped: Vec<String>,
    pub kept: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "A4452c: a user-requested fresh Mode Agent run. Retries retain `request`."
)]
pub struct ModeRestartParams {
    #[serde(deserialize_with = "crate::agent::agent_id::deserialize")]
    #[schemars(schema_with = "crate::agent::agent_id::schema")]
    #[specta(type = String)]
    pub id: String,
    pub request: crate::Text<128, { crate::text::NONEMPTY }>,
    #[schemars(
        description = "U3801: the user's current App choice; omission preserves the Agent's selected choice."
    )]
    #[serde(
        default,
        rename = "permissionMode",
        skip_serializing_if = "Option::is_none"
    )]
    #[specta(optional, type = PermissionMode)]
    #[schemars(skip)]
    pub permission_mode: Option<PermissionMode>,
    #[schemars(
        description = "U3802: the App's current engine choice; omission keeps the Agent's Adapter."
    )]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = String)]
    pub engine: Option<String>,
    #[schemars(
        description = "A36: use the Agent's saved Model when present, then this App default."
    )]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = String)]
    pub model: Option<String>,
}
