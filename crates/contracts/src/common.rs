use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use specta::Type;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum ActorKind {
    User,
    Agent,
    Ext,
    #[schemars(
        description = "SH1: an accepted person on another Mac. `id` is their GitHub login, lower case."
    )]
    Guest,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "Who makes a call. `parent` is the Agent that started it, if any; a Guest's `parent` names the Guest's own Agent when one made the call."
)]
pub struct Actor {
    pub kind: ActorKind,
    pub id: String,
    pub parent: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(untagged)]
#[schemars(
    description = "An owner input: an explicit Actor, or `me`, an exact Rail name, `name:<Rail name>` or a canonical Agent id.\nThe Daemon resolves it before dispatch; stored owners are always Actors."
)]
pub enum Owner {
    Actor(Actor),
    Agent(String),
}

impl Owner {
    pub fn into_actor(self) -> Result<Actor, crate::Error> {
        match self {
            Self::Actor(actor) => Ok(actor),
            Self::Agent(_) => Err(crate::Error::UnresolvedOwner),
        }
    }
}

impl Actor {
    pub fn user() -> Self {
        Self {
            kind: ActorKind::User,
            id: "you".into(),
            parent: None,
        }
    }

    pub fn daemon() -> Self {
        Self {
            kind: ActorKind::Ext,
            id: "rupd".into(),
            parent: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Kind {
    Error,
    NeedsYou,
    Blocked,
    Working,
    Idle,
    Done,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
pub struct Status {
    pub kind: Kind,
    pub label: String,
    #[schemars(description = "Milliseconds since the Unix epoch.")]
    #[specta(type = specta_typescript::Number)]
    pub since: i64,
    #[schemars(
        description = "U3566c: a canonical nonnegative decimal counting the Agent's published finishes (direct\n`working` to `idle` or `done` transitions); `\"0\"` for a Workstream aggregate."
    )]
    pub finished: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(
        description = "WW1: why a `needs-you` Status waits; absent on every other Kind and on a Message ask."
    )]
    pub waiting: Option<Box<WaitingRecord>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Weight {
    Quick,
    Deep,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "WW1, QC1: the ask, what the Agent was doing, the answer keys, the Weight, and whether it is a stop (no dialog open) rather than an ask or permission."
)]
pub struct WaitingRecord {
    pub weight: Weight,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub stop: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ask: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keys: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub was_doing: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Verb {
    Read,
    Wrote,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "One logged read or write of a Todo, Pad or Agent order. `item` is `todo:<id>`, `pad:<name>` or `agent:<id>`."
)]
pub struct Touch {
    pub actor: Actor,
    pub verb: Verb,
    pub item: String,
    #[specta(type = specta_typescript::Number)]
    pub at: i64,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
pub struct IdentifyParams {
    pub actor: Actor,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "`app.attest`'s params: the secret the Daemon wrote to the App that started it (EP1)."
)]
pub struct AttestParams {
    pub secret: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "`events.subscribe`'s answer: the highest Event number saved when it was accepted, 0 for an empty log (I9)."
)]
pub struct SubscribeResult {
    #[specta(type = specta_typescript::Number)]
    pub head: u64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "`events.subscribe`: with `after`, replay every saved Event numbered above it, then stream live (D11)."
)]
pub struct SubscribeParams {
    #[serde(default)]
    #[specta(optional, type = specta_typescript::Number)]
    pub after: Option<u64>,
    #[schemars(
        description = "Replay every kept Event, decided atomically with appends. Cannot be combined with `after`."
    )]
    #[serde(default)]
    #[specta(optional)]
    pub kept: bool,
    #[schemars(
        description = "With `kept` or `after`, replay only the saved Events with these names; live Events of every name still follow. Ignored with neither."
    )]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    pub names: Option<Vec<String>>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
pub struct HistoryParams {
    pub item: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
pub struct TouchedParams {
    pub actor_id: String,
}

#[derive(Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "The existing daemon.ping reply; its literal true marker never changes the wire boolean."
)]
pub struct Ping {
    #[specta(type = Pong)]
    pub pong: bool,
    pub pid: u32,
    pub project: String,
    #[serde(rename = "projectKey")]
    pub project_key: String,
    pub contract: ContractFingerprint,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "kebab-case")]
#[schemars(
    description = "What a `daemon.busy` row counts: an RPC method, a periodic pass, or (FC8936a) the CPU of the threads of one kind (`runtime`, `watcher`, `blocking`) and of waited children (`child`), or one child process kind (`spawn`)."
)]
pub enum BusyKind {
    Method,
    Pass,
    Spawn,
    Runtime,
    Watcher,
    Blocking,
    Child,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "One row of `daemon.busy`: what a method or pass did since the Daemon started. `wall_ms` is wall-clock\ntime from entry to return, waits included; `cpu_ms` is the CPU the call used, the CPU of the threads\nthat ran it plus that of the children it waited for."
)]
pub struct BusyRow {
    pub name: String,
    pub kind: BusyKind,
    #[specta(type = specta_typescript::Number)]
    pub calls: u64,
    pub wall_ms: f64,
    pub cpu_ms: f64,
}

#[derive(Serialize, Deserialize, Type, JsonSchema)]
pub struct ContractFingerprint {
    pub fingerprint: String,
}

struct Pong;
impl Type for Pong {
    fn definition(_: &mut specta::Types) -> specta::datatype::DataType {
        specta::datatype::DataType::Reference(specta_typescript::define("true"))
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(tag = "kind", rename_all = "kebab-case")]
#[schemars(
    description = "Structured JSON-RPC error data a caller acts on: Event replay recovery, or a link another Project owns."
)]
pub enum RpcErrorData {
    EventsExpired {
        #[schemars(description = "The oldest Event number the authoritative log still retains.")]
        #[specta(type = specta_typescript::Number)]
        oldest: u64,
    },
    #[schemars(
        description = "`link.read` names an object of another Project; the Daemon of the link's Project answers it."
    )]
    OtherProject,
    #[schemars(
        description = "A failed cross-Project launch retained its row and Worktree; inspect it before retrying."
    )]
    StartFailed {
        path: String,
        id: String,
        cause: String,
    },
    UndoParent {
        id: String,
        name: String,
    },
    UndoIdentity {
        id: String,
        name: String,
    },
    UndoPadName {
        name: String,
    },
}
