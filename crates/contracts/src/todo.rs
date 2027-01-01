use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::common::{Actor, Owner};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "lowercase")]
#[schemars(description = "A Todo's optional urgency; unset is distinct from Low.")]
pub enum Priority {
    Low,
    Medium,
    High,
    Urgent,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "lowercase")]
#[schemars(
    description = "T9430a: who settles a Todo, set by the Actor that writes it. Risk is low or high; a check or only taste settles it."
)]
pub enum Handling {
    #[schemars(description = "Low risk, a check settles it: runs unattended.")]
    Unattended,
    #[schemars(description = "Low risk, only taste settles it: a cheap prototype first.")]
    Prototype,
    #[schemars(description = "High risk, a check settles it: a sandbox check first.")]
    Sandbox,
    #[schemars(description = "High risk, only taste settles it: goes to the user.")]
    User,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
pub struct Todo {
    pub id: u32,
    pub title: String,
    pub body: String,
    pub done: bool,
    #[schemars(
        description = "SH2: counts the Todo's Changes, from 1 at creation; a guarded write against another Revision is CONFLICT."
    )]
    #[serde(default)]
    #[specta(type = specta_typescript::Number)]
    pub revision: u64,
    pub blockers: Vec<u32>,
    #[schemars(description = "Derived: at least one blocker is not done. Never stored.")]
    pub blocked: bool,
    #[specta(type = specta_typescript::Number)]
    pub created_at: i64,
    #[schemars(
        description = "T30: the time of the Todo's last Change (title, body, done, owner, blockers or priority); `created_at` on creation. A Todo from before this field reads its latest Change time, or `created_at`."
    )]
    #[serde(default)]
    #[specta(type = specta_typescript::Number)]
    pub updated_at: i64,
    #[schemars(
        description = "The Actor whose `todo.create` made this Todo. A Todo from before this field reads as `Actor::user()`."
    )]
    pub creator: Actor,
    #[schemars(
        description = "The Workstream (a Rail id) this Todo belongs to; `None` is the Project root. A Todo from before this field reads as `None`."
    )]
    pub home: Option<String>,
    #[schemars(
        description = "Who does the work (T16): the user, one Agent, an Extension granted `todos.own` (HU3), or `None` for Unassigned. Never `creator`."
    )]
    pub owner: Option<Actor>,
    #[schemars(
        description = "Links to Pads and Pad sections (T27), in the order added. A Todo from before refs reads none."
    )]
    #[serde(default)]
    pub refs: Vec<String>,
    #[schemars(description = "U4698c: unset is no priority.")]
    #[serde(default)]
    pub priority: Option<Priority>,
    #[schemars(
        description = "T7708a: the number of the pull request in the Project's repository that completes this Todo when it merges; `None` when unlinked."
    )]
    #[serde(default)]
    pub pr: Option<u32>,
    #[schemars(
        description = "SA11346b: whether the merge of `pr` completes this Todo; `false` records the merge and leaves the Todo open, for a Todo the PR is one step of. A Todo from before this field reads `true`."
    )]
    #[serde(default = "closes", skip_serializing_if = "is_closing")]
    #[specta(optional, type = bool)]
    pub pr_closes: bool,
    #[schemars(
        description = "T9432a: one line of at most 200 characters saying how the bet is measured; unset shows nothing."
    )]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = String)]
    pub metric: Option<String>,
    #[schemars(
        description = "T9432a: the calendar date `YYYY-MM-DD` on which the owner wakes to keep, change or kill the bet; unset shows nothing."
    )]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = String)]
    pub kill_on: Option<String>,
    #[schemars(description = "T9430a: unset is the Todo as before this field.")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = Option<Handling>)]
    pub handling: Option<Handling>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "M11326a: which Todos `todo.list` keeps. Every field is optional; `rup` and the `todo_list` tool answer open Todos only, 50 at most, when `done` and `limit` are omitted."
)]
pub struct ListParams {
    #[schemars(
        description = "Keeps only Todos this owner holds: `me`, a Rail name, `name:<Rail name>`, a canonical Agent id or an explicit Actor."
    )]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = Owner)]
    pub owner: Option<Owner>,
    #[schemars(
        description = "Keeps only Todos with this `done`; the `todo_list` tool and `rup` treat omitted as false."
    )]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = bool)]
    pub done: Option<bool>,
    #[schemars(
        range(min = 1, max = 500),
        description = "Keeps the first this many, 1 to 500."
    )]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = specta_typescript::Number)]
    pub limit: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "A Todo as `todo.list` replies: every field of [`Todo`] but `body`, so a list's size does not grow with the text (RE8934b). Read the body with `todo.get`."
)]
pub struct TodoRow {
    pub id: u32,
    pub title: String,
    pub done: bool,
    #[schemars(
        description = "SH2: counts the Todo's Changes, from 1 at creation; a guarded write against another Revision is CONFLICT."
    )]
    #[serde(default)]
    #[specta(type = specta_typescript::Number)]
    pub revision: u64,
    pub blockers: Vec<u32>,
    #[schemars(description = "Derived: at least one blocker is not done. Never stored.")]
    pub blocked: bool,
    #[specta(type = specta_typescript::Number)]
    pub created_at: i64,
    #[schemars(
        description = "T30: the time of the Todo's last Change (title, body, done, owner, blockers or priority); `created_at` on creation. A Todo from before this field reads its latest Change time, or `created_at`."
    )]
    #[serde(default)]
    #[specta(type = specta_typescript::Number)]
    pub updated_at: i64,
    #[schemars(
        description = "The Actor whose `todo.create` made this Todo. A Todo from before this field reads as `Actor::user()`."
    )]
    pub creator: Actor,
    #[schemars(
        description = "The Workstream (a Rail id) this Todo belongs to; `None` is the Project root. A Todo from before this field reads as `None`."
    )]
    pub home: Option<String>,
    #[schemars(
        description = "Who does the work (T16): the user, one Agent, an Extension granted `todos.own` (HU3), or `None` for Unassigned. Never `creator`."
    )]
    pub owner: Option<Actor>,
    #[schemars(
        description = "Links to Pads and Pad sections (T27), in the order added. A Todo from before refs reads none."
    )]
    #[serde(default)]
    pub refs: Vec<String>,
    #[schemars(description = "U4698c: unset is no priority.")]
    #[serde(default)]
    pub priority: Option<Priority>,
    #[schemars(
        description = "T7708a: the number of the pull request in the Project's repository that completes this Todo when it merges; `None` when unlinked."
    )]
    #[serde(default)]
    pub pr: Option<u32>,
    #[schemars(
        description = "SA11346b: whether the merge of `pr` completes this Todo; `false` records the merge and leaves the Todo open, for a Todo the PR is one step of. A Todo from before this field reads `true`."
    )]
    #[serde(default = "closes", skip_serializing_if = "is_closing")]
    #[specta(optional, type = bool)]
    pub pr_closes: bool,
    #[schemars(
        description = "T9432a: one line of at most 200 characters saying how the bet is measured; unset shows nothing."
    )]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = String)]
    pub metric: Option<String>,
    #[schemars(
        description = "T9432a: the calendar date `YYYY-MM-DD` on which the owner wakes to keep, change or kill the bet; unset shows nothing."
    )]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = String)]
    pub kill_on: Option<String>,
    #[schemars(description = "T9430a: unset is the Todo as before this field.")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = Option<Handling>)]
    pub handling: Option<Handling>,
}

impl From<Todo> for TodoRow {
    fn from(todo: Todo) -> Self {
        let Todo {
            id,
            title,
            body: _,
            done,
            revision,
            blockers,
            blocked,
            created_at,
            updated_at,
            creator,
            home,
            owner,
            refs,
            priority,
            pr,
            pr_closes,
            metric,
            kill_on,
            handling,
        } = todo;
        Self {
            id,
            title,
            done,
            revision,
            blockers,
            blocked,
            created_at,
            updated_at,
            creator,
            home,
            owner,
            refs,
            priority,
            pr,
            pr_closes,
            metric,
            kill_on,
            handling,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "One qualifying Hand-off for a Todo's current owner after its last owner change.\nProject-scoped, at most one per Todo, ordered by Change.seq; no History Values."
)]
pub struct Handed {
    pub todo: u32,
    pub owner: Actor,
    pub seq: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
pub struct CreateParams {
    pub title: String,
    pub body: Option<String>,
    pub blockers: Option<Vec<u32>>,
    #[schemars(description = "Omitted or `None` is Unassigned.")]
    #[specta(optional, type = Owner)]
    pub owner: Option<Owner>,
    #[schemars(description = "U4698c: unset is no priority.")]
    #[serde(default)]
    #[specta(optional, type = Option<Priority>)]
    pub priority: Option<Priority>,
    #[schemars(
        description = "T7708a: a pull request number of the Project's repository, at least 1; omitted or `null` is unlinked."
    )]
    #[serde(default)]
    #[specta(optional, type = Option<u32>)]
    pub pr: Option<u32>,
    #[schemars(
        description = "SA11346b: `false` makes the PR's merge leave the Todo open; omitted is `true`."
    )]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = bool)]
    pub pr_closes: Option<bool>,
    #[schemars(
        description = "T9432a: one line of at most 200 characters; omitted or `null` is unset."
    )]
    #[serde(default)]
    #[specta(optional, type = Option<String>)]
    pub metric: Option<String>,
    #[schemars(description = "T9432a: a calendar date `YYYY-MM-DD`; omitted or `null` is unset.")]
    #[serde(default)]
    #[specta(optional, type = Option<String>)]
    pub kill_on: Option<String>,
    #[schemars(
        description = "T9430a: who settles the Todo: unattended, prototype, sandbox or user; omitted or `null` is unset."
    )]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = Option<Handling>)]
    pub handling: Option<Handling>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "Sets the owner, `None` for Unassigned. `expected_change` is the last captured History Change\nsequence; mismatch is CONFLICT, and omission is unconditional."
)]
pub struct AssignParams {
    #[serde(deserialize_with = "todo_id")]
    #[schemars(schema_with = "todo_id_schema")]
    #[specta(type = u32)]
    pub id: u32,
    pub owner: Option<Owner>,
    #[specta(optional, type = u32)]
    pub expected_change: Option<u32>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "T25: the Daemon hands `agent` its first open, unblocked Todo not yet handed to it (T26)."
)]
pub struct HandParams {
    pub agent: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
pub struct TodoId {
    #[serde(deserialize_with = "todo_id")]
    #[schemars(schema_with = "todo_id_schema")]
    #[specta(type = u32)]
    pub id: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "Changes title, body, priority, handling or the PR link. `expected_change` is the last captured History Change sequence;\nmismatch is CONFLICT, a removed Todo is NOT_FOUND, and omission is unconditional."
)]
pub struct UpdateParams {
    #[serde(deserialize_with = "todo_id")]
    #[schemars(schema_with = "todo_id_schema")]
    #[specta(type = u32)]
    pub id: u32,
    pub title: Option<String>,
    pub body: Option<String>,
    #[schemars(
        description = "Omitted preserves priority; null clears it; otherwise low, medium, high or urgent."
    )]
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    #[specta(optional, type = Option<Priority>)]
    pub priority: Option<Option<Priority>>,
    #[schemars(
        description = "T7708a: omitted preserves the link; null clears it; a number of at least 1 sets it."
    )]
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    #[specta(optional, type = Option<u32>)]
    pub pr: Option<Option<u32>>,
    #[schemars(
        description = "SA11346b: omitted leaves it; `false` makes the PR's merge leave the Todo open, `true` completes it."
    )]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = bool)]
    pub pr_closes: Option<bool>,
    #[schemars(
        description = "T9432a: omitted preserves the metric; null clears it; a line of at most 200 characters sets it."
    )]
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    #[specta(optional, type = Option<String>)]
    pub metric: Option<Option<String>>,
    #[schemars(
        description = "T9432a: omitted preserves the date; null clears it; `YYYY-MM-DD` sets it."
    )]
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    #[specta(optional, type = Option<String>)]
    pub kill_on: Option<Option<String>>,
    #[schemars(
        description = "T9430a: omitted preserves handling; null clears it; otherwise unattended, prototype, sandbox or user."
    )]
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    #[specta(optional, type = Option<Handling>)]
    pub handling: Option<Option<Handling>>,
    #[specta(optional, type = u32)]
    pub expected_change: Option<u32>,
    #[schemars(
        description = "SH2: the Todo's Revision the caller read; a different one is CONFLICT naming the current Revision. Omitted writes as before."
    )]
    #[serde(default, rename = "expectedRevision")]
    #[specta(optional, type = Option<specta_typescript::Number>)]
    pub expected_revision: Option<u64>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "SH2: marks a Todo done or open again. `expectedRevision` mismatch is CONFLICT naming the current Revision; omitted is unconditional."
)]
pub struct DoneParams {
    #[serde(deserialize_with = "todo_id")]
    #[schemars(schema_with = "todo_id_schema")]
    #[specta(type = u32)]
    pub id: u32,
    #[serde(default, rename = "expectedRevision")]
    #[specta(optional, type = Option<specta_typescript::Number>)]
    pub expected_revision: Option<u64>,
}

fn todo_id<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<u32, D::Error> {
    digits_id(deserializer, 529)
}

pub(crate) fn digits_id<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
    example: u32,
) -> Result<u32, D::Error> {
    let sent = serde_json::Value::deserialize(deserializer)?;
    let id = match &sent {
        serde_json::Value::Number(n) => n.as_u64(),
        serde_json::Value::String(s) if !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()) => {
            s.parse().ok()
        }
        _ => None,
    };
    id.and_then(|id| u32::try_from(id).ok()).ok_or_else(|| {
        serde::de::Error::custom(format!("id must be a number: {example}, not {sent}"))
    })
}

fn todo_id_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
    schemars::json_schema!({
        "description": "The Todo's id: an integer, or a string of digits.",
        "anyOf": [
            {"type": "integer", "minimum": 0, "maximum": u32::MAX},
            {"type": "string", "pattern": "^[0-9]+$"}
        ]
    })
}

fn closes() -> bool {
    true
}

fn is_closing(value: &bool) -> bool {
    *value
}

fn present<'de, T: Deserialize<'de>, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<Option<Option<T>>, D::Error> {
    Option::<T>::deserialize(d).map(Some)
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "Replaces the whole blocker list. A list that would make a cycle is an error.\n`expected_change` is the last captured History Change sequence; mismatch is CONFLICT,\na removed Todo is NOT_FOUND, and omission is unconditional."
)]
pub struct SetBlockersParams {
    #[serde(deserialize_with = "todo_id")]
    #[schemars(schema_with = "todo_id_schema")]
    #[specta(type = u32)]
    pub id: u32,
    pub blockers: Vec<u32>,
    #[specta(optional, type = u32)]
    pub expected_change: Option<u32>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "Moves a Todo to a Workstream, or to the Project root when `home` is `None`."
)]
pub struct MoveParams {
    #[serde(deserialize_with = "todo_id")]
    #[schemars(schema_with = "todo_id_schema")]
    #[specta(type = u32)]
    pub id: u32,
    pub home: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "Puts a Todo before another in the Todo order, or last when `before` is `None`."
)]
pub struct ReorderParams {
    #[serde(deserialize_with = "todo_id")]
    #[schemars(schema_with = "todo_id_schema")]
    #[specta(type = u32)]
    pub id: u32,
    pub before: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "The values a Todo's history follows; list and Rail replies never carry these changes."
)]
pub struct Values {
    pub title: String,
    pub body: String,
    pub done: bool,
    pub blockers: Vec<u32>,
    #[schemars(description = "A change recorded before owners existed reads `None`.")]
    #[serde(default)]
    pub owner: Option<Actor>,
    #[schemars(description = "U4698c: unset is no priority.")]
    #[serde(default)]
    pub priority: Option<Priority>,
    #[schemars(description = "T9432a.")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = String)]
    pub metric: Option<String>,
    #[schemars(description = "T9432a.")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = String)]
    pub kill_on: Option<String>,
    #[schemars(description = "T9430a: a change recorded before handling reads `None`.")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = Option<Handling>)]
    pub handling: Option<Handling>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
pub struct Change {
    pub seq: u32,
    #[schemars(
        description = "Authenticated writer; history recorded before T19 has no known Actor."
    )]
    #[serde(default)]
    pub actor: Option<Actor>,
    #[schemars(
        description = "Unix milliseconds when the Daemon recorded the Change; history recorded before it has no time."
    )]
    #[serde(default)]
    #[specta(type = Option<specta_typescript::Number>)]
    pub changed_at: Option<i64>,
    #[schemars(
        description = "T26: the Agent this Change handed the Todo to (`before` and `after` are equal); absent on every other Change."
    )]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = Actor)]
    pub handed: Option<Actor>,
    #[schemars(description = "None denotes creation or an old Todo's current baseline.")]
    pub before: Option<Values>,
    pub after: Values,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
pub struct History {
    pub changes: Vec<Change>,
    #[schemars(description = "The first change after the calling Actor's last read Touch.")]
    pub unread: Option<u32>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "Acknowledge only a fetched change, never changes made after the fetch.")]
pub struct ReadHistoryParams {
    #[serde(deserialize_with = "todo_id")]
    #[schemars(schema_with = "todo_id_schema")]
    #[specta(type = u32)]
    pub id: u32,
    pub through: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "A line on a Todo from the user or an Agent (T20). Not a Message and not History."
)]
pub struct Comment {
    pub id: u32,
    #[schemars(description = "The authenticated Actor that called `todo.comment`.")]
    pub author: Actor,
    pub body: String,
    #[specta(type = specta_typescript::Number)]
    pub created_at: i64,
    #[schemars(
        description = "An Agent's comment is unread until the user opens the Todo (T23); the user's own is born read."
    )]
    pub read: bool,
    #[schemars(
        description = "HU5: set on the comment `todo.ask` posted; a comment from before HU5 reads none."
    )]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    pub question: Option<Question>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "HU5: one fact the App draws under a question, in the `fact-row` shape of an Extension's panel (HU6)."
)]
pub struct Fact {
    pub icon: crate::extension::Icon,
    #[schemars(length(max = 200))]
    pub label: String,
    #[schemars(length(max = 200))]
    pub value: String,
}

pub const MAX_FACTS: usize = 4;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "HU5: what the question comment of a Todo adds to the comment.")]
pub struct Question {
    pub choices: Vec<String>,
    pub facts: Vec<Fact>,
    #[schemars(
        description = "False once an answer or an owner change closed it (QuestionMeansYou)."
    )]
    pub open: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "HU5: the Todo's holder asks the user on the Todo's thread. The user becomes the owner and the lease ends until the user answers."
)]
pub struct AskParams {
    #[serde(deserialize_with = "todo_id")]
    #[schemars(schema_with = "todo_id_schema")]
    #[specta(type = u32)]
    pub id: u32,
    pub text: String,
    #[serde(default)]
    #[specta(optional, type = Vec<String>)]
    pub choices: Option<Vec<String>>,
    #[schemars(description = "At most four.")]
    #[serde(default)]
    #[specta(optional, type = Vec<Fact>)]
    pub facts: Option<Vec<Fact>>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "HU5: closes the Todo's open question with `text` or with one of its `choice`s, and returns the Todo to the asking Extension."
)]
pub struct AnswerParams {
    #[serde(deserialize_with = "todo_id")]
    #[schemars(schema_with = "todo_id_schema")]
    #[specta(type = u32)]
    pub id: u32,
    #[serde(default)]
    #[specta(optional, type = String)]
    pub text: Option<String>,
    #[serde(default)]
    #[specta(optional, type = String)]
    pub choice: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "Adds a comment to a Todo. The author is the calling Actor, never a param. An Agent's body is one line of at most 280 characters, then at most one closed `For Agents` fold (T21)."
)]
pub struct CommentParams {
    #[serde(deserialize_with = "todo_id")]
    #[schemars(schema_with = "todo_id_schema")]
    #[specta(type = u32)]
    pub id: u32,
    pub body: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "Adds or removes a link to a Pad or Pad section on a Todo (T27): `roundup://pad/<name>?project=<key>`, ending in `#<heading>` for a section."
)]
pub struct RefParams {
    #[serde(deserialize_with = "todo_id")]
    #[schemars(schema_with = "todo_id_schema")]
    #[specta(type = u32)]
    pub id: u32,
    pub url: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "lowercase")]
#[schemars(
    description = "Whether the Pad or heading a ref names exists now; computed at read, never stored."
)]
pub enum RefState {
    Ok,
    Missing,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "One ref of a Todo with its state (T27).")]
pub struct Ref {
    pub url: String,
    pub state: RefState,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "lowercase")]
#[schemars(
    description = "What the Daemon read of a Todo's linked pull request (T7708b). Only `merged` completes the Todo."
)]
pub enum PrState {
    Merged,
    Open,
    Draft,
    Closed,
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "One read of a Todo's linked pull request; `cause` is one line, set only when `state` is `unknown`."
)]
pub struct PrCheck {
    pub id: u32,
    pub pr: u32,
    pub state: PrState,
    pub cause: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "An unread Agent comment with the Todo it sits on (T23).")]
pub struct UnreadComment {
    pub todo: u32,
    pub title: String,
    pub comment: Comment,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn m1_create_params_schema_requires_only_the_title() {
        let schema = serde_json::to_value(schemars::schema_for!(CreateParams)).unwrap();
        assert_eq!(schema["required"], serde_json::json!(["title"]));
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, specta::Type, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(
    description = "A caller-captured key binds one exact chosen set in its original Project.\nRetry only with the same key and ids after an unknown transport outcome."
)]
pub struct DeleteParams {
    pub operation: crate::agent::OperationKey,
    pub ids: Vec<u32>,
}

#[derive(Clone, Debug, Serialize, Deserialize, specta::Type, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(
    description = "Selects retained Daemon data, never a caller-authored replacement snapshot."
)]
pub struct DeletionParams {
    pub operation: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum DeletionState {
    Deleted,
    Restored,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type, JsonSchema)]
#[schemars(
    description = "Acknowledged successful subset and absent chosen ids. RPC refusal acknowledges no\ndeletion; a lost reply is unknown until todo.deletion or equal-key replay responds.\nA null reconciliation has no retained operation: retry the SAME key, never a new one."
)]
pub struct Deletion {
    pub operation: String,
    pub deleted: Vec<u32>,
    pub missing: Vec<u32>,
    pub state: DeletionState,
    #[schemars(
        description = "Server-created restored identity. Redo must echo this acknowledgement from\nrestore or readback; the same operation key in another Project cannot match."
    )]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = String)]
    pub restoration: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, specta::Type, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(
    description = "Redo only the successful restored subset of `source` in this Project, for its Actor.\nCapture a fresh `operation` before dispatch. Replay that pair or read todo.deletion\nwith the new key after an unknown reply. Restore the new operation to undo again.\nChanged/replaced targets refuse atomically; repair the cause and retry the same pair."
)]
pub struct RedoParams {
    pub source: String,
    pub restoration: String,
    pub operation: String,
}
