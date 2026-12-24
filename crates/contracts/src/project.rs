use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use specta::Type;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
pub struct Worktrees {
    pub on: bool,
    #[schemars(
        description = "The command Landing runs in a Worktree before it fast-forwards the Base. `None` is\nallowed: isolation needs no check, though Landing then refuses (`check_missing`)."
    )]
    pub check: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "I12: what `project.setWorktrees` takes. An omitted `on` leaves Worktrees as it is."
)]
pub struct SetWorktrees {
    #[serde(default)]
    pub on: Option<bool>,
    #[schemars(
        description = "The command Landing runs in a Worktree before it fast-forwards the Base."
    )]
    pub check: Option<String>,
    #[serde(default)]
    #[schemars(
        description = "WL10755f: the key of the Project to change, the name of its data folder; omitted, the caller's own Project."
    )]
    pub project: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "G2542a, G2542c: the Project's prepared-directory mode, set only by explicit local user\nconfiguration. A non-empty `enrolled` turns the mode on (with `worktrees` on); each path is\nan existing Worktree of this repository that the Project already prepared."
)]
pub struct Prepared {
    pub enrolled: Vec<String>,
    #[schemars(
        description = "Run in the directory, with `sh -c`, on every assignment; exit 0 before the Agent starts."
    )]
    pub readiness: Option<String>,
    #[schemars(description = "Positive: how long the readiness command may run, in milliseconds.")]
    #[specta(type = Option<specta_typescript::BigInt>)]
    pub timeout_ms: Option<u64>,
    #[schemars(
        description = "Run only by `project.prepareDirectory`, before the readiness command; never at launch."
    )]
    pub setup: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "G2542a: `project.prepareDirectory`, the explicit preparation of one unavailable directory."
)]
pub struct PrepareParams {
    pub path: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "M2219: whether Agents launch with the roundup MCP server; a Project that never set it reads `on: true`."
)]
pub struct Mcp {
    pub on: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(
    description = "MC30: `project.setMachine`, the Machine a Project's folder is on, by its name in herdr-core's\n`machine.list`; `None` is this Mac. A Project has exactly one."
)]
pub struct SetMachine {
    pub machine: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
pub struct ProjectSettings {
    pub worktrees: Worktrees,
    #[schemars(
        description = "A36: the Model and Effort the user set per Role, and the Models a Door may start a child on."
    )]
    pub models: ProjectModels,
    pub mcp: Mcp,
    #[schemars(description = "MC30: the Machine the folder is on; `None` is this Mac.")]
    pub machine: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "A36: one Model or Effort the Adapter offers. Outside the Adapter `id` is opaque (P4)."
)]
pub struct Choice {
    pub id: String,
    pub label: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "U3802: one Engine's whole offer: its identity and the Models and Efforts its Adapter starts.\nOutside the Engine's Adapter `id` is opaque (P4)."
)]
pub struct EngineOffer {
    pub id: String,
    pub label: String,
    pub models: Vec<Choice>,
    pub efforts: Vec<Choice>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "A36: `models.list`, every Engine this Daemon can start, each with its own Models and Efforts."
)]
pub struct ModelList {
    pub engines: Vec<EngineOffer>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "A36: the Engine, Model and Effort of one Role; `None` passes nothing, so the user's own\ndefault applies. A Role's Model and Effort are its Engine's."
)]
pub struct RoleModels {
    pub role: String,
    #[schemars(
        description = "U3802: the Engine this Role's starts use; `None` keeps the Daemon's current Adapter."
    )]
    pub engine: Option<String>,
    pub model: Option<String>,
    pub effort: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "A36: what `project.setModels` takes and `project.get` returns.")]
pub struct ProjectModels {
    pub roles: Vec<RoleModels>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(description = "M8: ask the App to open the Project at `path`.")]
pub struct OpenParams {
    #[schemars(description = "An absolute path to an existing folder.")]
    pub path: String,
    #[schemars(
        description = "MC30: the Machine the folder is on, by its name in `machine.list`; absent is this Mac."
    )]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub machine: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "A5765b: the canonical folder the App has established is open.")]
pub struct Opened {
    pub path: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "lowercase")]
#[schemars(description = "A5765a: the root row to create in the target Project.")]
pub enum StartKind {
    Agent,
    Workstream,
    Mode,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(
    description = "A5765: start work through the registered App and the target Project's normal Add policy."
)]
pub struct StartParams {
    pub path: String,
    pub kind: StartKind,
    pub name: String,
    pub prompt: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "A5765a: the created target row, qualified by its canonical Project path."
)]
pub struct StartedRow {
    pub path: String,
    pub kind: StartKind,
    pub id: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(
    description = "X9480a: change a Todo of another open Project through the App; no row or Worktree is made."
)]
pub struct TodoUpdateParams {
    pub path: String,
    pub id: u32,
    pub title: Option<String>,
    pub body: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(
    description = "X9480a, X9480b: hand a Todo of another open Project to an owner through the App."
)]
pub struct TodoAssignParams {
    pub path: String,
    pub id: u32,
    pub owner: Option<crate::Owner>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "M8: ask the App to give this Project another name (S10's rule, but never empty)."
)]
pub struct RenameParams {
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(tag = "kind", rename_all = "lowercase")]
#[schemars(description = "M8: a rename request delivered to the App as an Event.")]
pub enum Requested {
    Rename { path: String, name: String },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "D8: one Agent's Resource use, what `project.resources` returns for it.")]
pub struct AgentResources {
    pub id: String,
    #[schemars(
        description = "Resident memory of the Agent's program and every program it started."
    )]
    #[specta(type = specta_typescript::Number)]
    pub memory_bytes: u64,
    #[schemars(
        description = "Share of one core since the previous sample, summed over the same tree (100 is one core)."
    )]
    #[specta(type = specta_typescript::Number)]
    pub cpu_percent: f64,
    #[schemars(description = "The size of the Agent's Worktree; `None` for an Agent with none.")]
    #[specta(type = Option<specta_typescript::Number>)]
    pub disk_bytes: Option<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "lowercase")]
#[schemars(
    description = "RE10700: how hard an Agent loads a busy Mac: `high` from half a core, `heavy` from two cores."
)]
pub enum LoadLevel {
    High,
    Heavy,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "RE10700: one program name of an Agent's Mac load and the cores it uses.")]
pub struct LoadProgram {
    pub name: String,
    #[schemars(description = "Cores used since the previous reading, to one decimal.")]
    #[specta(type = specta_typescript::Number)]
    pub cores: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "RE10700: an Agent's Mac load, read only while the Mac's 1-minute load average is above its core count."
)]
pub struct AgentLoad {
    pub level: LoadLevel,
    #[schemars(description = "Cores the Agent's programs use together, to one decimal.")]
    #[specta(type = specta_typescript::Number)]
    pub cores: f64,
    #[schemars(description = "The Agent's busiest program names, at most three, busiest first.")]
    pub top: Vec<LoadProgram>,
    #[schemars(description = "Bytes its programs write to disk per second, to 100 kB.")]
    #[specta(type = specta_typescript::Number)]
    pub written_bytes_per_sec: u64,
    #[schemars(description = "RE10701: set when this Agent's Worktree feeds a hot fseventsd.")]
    pub fseventsd: Option<Box<FseventsdBlame>>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "RE10701: fseventsd, macOS's file-event daemon, is hot and this Agent's Worktree had the most file events."
)]
pub struct FseventsdBlame {
    #[schemars(description = "Physical footprint, resident plus compressed, to 100 MB.")]
    #[specta(type = specta_typescript::Number)]
    pub memory_bytes: u64,
    #[schemars(description = "Cores fseventsd uses, to one decimal.")]
    #[specta(type = specta_typescript::Number)]
    pub cores: f64,
    #[schemars(
        description = "The Worktree's busiest top-level directories, at most three, each ending in `/`."
    )]
    pub dirs: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "RE9023, RE10700: an Agent's Resource use moved; `load` is its Mac load now, `None` while it loads the Mac under half a core or the Mac is not busy."
)]
pub struct ResourcesChangedEvent {
    pub id: String,
    pub load: Option<AgentLoad>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "OVL1: the Mac's load now; `overloaded` is kept by the Daemon from tick to tick."
)]
pub struct MacLoad {
    #[schemars(description = "The 1-minute load average.")]
    pub load: f64,
    #[schemars(description = "Logical cores.")]
    #[specta(type = specta_typescript::Number)]
    pub cores: u64,
    #[schemars(
        description = "Over 8 times the cores by the 1- and 5-minute averages, until the 1-minute one is at 4 times or under."
    )]
    pub overloaded: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "lowercase")]
#[schemars(
    description = "U2875a: how far back `project.importDiscover` looks, counted from the call."
)]
pub enum ImportPeriod {
    Day,
    Week,
    Month,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
pub struct ImportDiscoverParams {
    #[schemars(
        description = "Read the last list published by this Agent in this Project; absent uses direct discovery."
    )]
    #[serde(default)]
    #[specta(optional, type = String)]
    pub agent: Option<String>,
    pub period: ImportPeriod,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "One recent conversation the user may import. `revision` binds a confirmation to what was shown."
)]
pub struct ImportCandidate {
    pub source: String,
    pub title: String,
    #[schemars(
        description = "The conversation's working directory, relative to the Project (\"\" is the Project folder)."
    )]
    pub cwd: String,
    #[specta(type = specta_typescript::BigInt)]
    pub last_activity_ms: i64,
    pub revision: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(
    description = "Why a saved conversation cannot be selected. Diagnostics never determine this cause."
)]
pub enum ImportExclusionCause {
    AlreadyImported,
    AmbiguousProject,
    MissingDirectory,
    NoDirectory,
    TooManyDirectories,
    InsideWorktree,
    DuplicateSource,
    UnknownActivity,
    NoCompleteRecords,
    UnsupportedSource,
    PreviewLimit,
    RecordLimit,
    SnapshotLimit,
    MalformedRecord,
    SubagentRecord,
    ForeignIdentity,
    MetadataLimit,
    IncompleteMetadata,
    SdkUnreadable,
    RecordsMissing,
    InsideRoundup,
    LiveWithoutRecords,
    #[serde(other)]
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "A conversation that is not selectable, with diagnostic details.")]
pub struct ImportExclusion {
    pub source: String,
    pub cause: ImportExclusionCause,
    pub reason: String,
    #[schemars(description = "The conversation's title, when it is known.")]
    pub title: Option<String>,
    #[schemars(
        description = "Its last activity, or the source file's modified time when none is recorded."
    )]
    #[specta(type = Option<specta_typescript::BigInt>)]
    pub last_activity_ms: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "Newest first; equal times by source identity.")]
pub struct ImportDiscovery {
    pub candidates: Vec<ImportCandidate>,
    pub excluded: Vec<ImportExclusion>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "U3523a: what `import.list` reads. `period` is as in `project.importDiscover`."
)]
pub struct ImportListParams {
    pub period: ImportPeriod,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "U3523a: a live Claude Code session as `claude agents --json` reported it; each field only\nwhen the program supplied it. roundup never signals or writes `pid`."
)]
pub struct ImportLive {
    pub pid: Option<u32>,
    pub cwd: Option<String>,
    pub name: Option<String>,
    pub busy: Option<bool>,
    #[specta(type = Option<specta_typescript::BigInt>)]
    pub started_at_ms: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "U3523a: one session `import.list` offers, once. `revision` binds an approval to what was listed."
)]
pub struct ImportListed {
    pub source: String,
    pub title: String,
    #[schemars(
        description = "The first recorded directory inside the Project, relative to it (\"\" is the Project folder)."
    )]
    pub cwd: String,
    #[specta(type = specta_typescript::BigInt)]
    pub last_activity_ms: i64,
    pub revision: String,
    pub live: Option<ImportLive>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "U3523a, U3523f: read-only; newest first, equal times by source identity. `notices` are what the\nSDK sidecar printed; `sdk` is its pinned version."
)]
pub struct ImportList {
    pub candidates: Vec<ImportListed>,
    pub excluded: Vec<ImportExclusion>,
    pub notices: Vec<String>,
    pub sdk: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
pub struct ImportSelection {
    pub source: String,
    pub revision: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "U2875b: import the user's selection into this Project. At most 50 selections per call."
)]
pub struct ImportCommitParams {
    #[schemars(
        description = "When confirming an Agent list, bind every pick to its retained preview. User-only."
    )]
    #[serde(default)]
    #[specta(optional, type = String)]
    pub agent: Option<String>,
    pub selections: Vec<ImportSelection>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(
    description = "Whether a per-source import failure proves refusal or leaves completion unconfirmed."
)]
pub enum ImportDisposition {
    Failed,
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "The original RPC identity and diagnostic, plus its per-source certainty."
)]
pub struct ImportFailure {
    #[specta(type = specta_typescript::Number)]
    pub code: i64,
    pub message: String,
    pub outcome: ImportDisposition,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "One source's result: the created (or earlier created) nodes, or the cause it was refused."
)]
pub struct ImportOutcome {
    pub source: String,
    pub workstream: Option<String>,
    pub agent: Option<String>,
    pub error: Option<ImportFailure>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
pub struct ImportResult {
    pub outcomes: Vec<ImportOutcome>,
}

#[derive(
    Debug, Clone, serde::Serialize, serde::Deserialize, specta::Type, schemars::JsonSchema,
)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[schemars(description = "Global naming preferences shared by every Project Daemon.")]
pub struct NamingSettings {
    pub automatic_renaming: bool,
    pub naming_guide: String,
}

impl NamingSettings {
    pub const DEFAULT_GUIDE: &'static str =
        "Use distinguishable meaningful name in title-case; at most 42 characters.";
    pub const OLD_DEFAULT_GUIDE: &'static str = "Use three hyphen-separated words in role-verb-object order, for example reviewer-checks-tests; at most 32 characters.";
}

impl Default for NamingSettings {
    fn default() -> Self {
        Self {
            automatic_renaming: true,
            naming_guide: NamingSettings::DEFAULT_GUIDE.into(),
        }
    }
}

#[derive(
    Debug, Clone, Default, serde::Serialize, serde::Deserialize, specta::Type, schemars::JsonSchema,
)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[schemars(
    description = "AF22: whether Agents report on their own, shared by every Project Daemon. Off unless the user turns it on."
)]
pub struct ReportingSettings {
    pub automatic_reports: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "PM1a: one tracked file of the Project folder that exists on disk.")]
pub struct MapFile {
    #[schemars(description = "Relative to the Project folder.")]
    pub path: String,
    #[schemars(
        description = "Lines in the working tree; 0 for an empty file, a binary file, a symlink and a submodule."
    )]
    #[specta(type = specta_typescript::Number)]
    pub lines: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "PM1b: a directory of the Project, with what it says about itself.")]
pub struct MapDirectory {
    #[schemars(description = "Relative to the Project folder; empty for the Project folder.")]
    pub path: String,
    pub description: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "`project.map`: the Project's tracked files and what each directory holds."
)]
pub struct ProjectMap {
    pub files: Vec<MapFile>,
    pub directories: Vec<MapDirectory>,
}
