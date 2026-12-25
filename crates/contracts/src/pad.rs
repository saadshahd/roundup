use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::Actor;
use crate::agent::RailVisibility;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
pub struct Pad {
    #[schemars(
        description = "Opaque never-reused creation identity within this Project; retain the Project too."
    )]
    pub incarnation: String,
    pub name: String,
    pub text: String,
    #[specta(type = specta_typescript::Number)]
    pub updated_at: i64,
    #[schemars(description = "1 at creation, plus one with each change to `text` (P15).")]
    #[specta(type = specta_typescript::Number)]
    pub revision: u64,
    #[schemars(
        description = "The Rail id of the Workstream the Pad belongs to, or `None` for the Project root (P12)."
    )]
    pub home: Option<String>,
    #[schemars(
        description = "`internal` Pads fold on the Pads tab (P7499a); nothing else treats them differently."
    )]
    #[serde(default)]
    pub visibility: RailVisibility,
    #[schemars(
        description = "LH19: who made the Pad. A Pad from before the Daemon kept it reads as the user's."
    )]
    #[serde(default = "Actor::user")]
    pub creator: Actor,
    #[schemars(
        description = "P18: on `pad.read {revision}` only, the Actor of the call that produced that Revision's text."
    )]
    #[serde(default, rename = "writtenBy", skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = Actor)]
    pub written_by: Option<Actor>,
    #[schemars(
        description = "P18: on `pad.read {revision}` only, whether that Revision is the live one."
    )]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = bool)]
    pub current: Option<bool>,
    #[schemars(
        description = "PA1: what the Agent wants of the user on this Pad; `None` when nothing is waiting."
    )]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = PadNeed)]
    pub need: Option<PadNeed>,
    #[serde(default)]
    #[specta(optional, type = bool)]
    pub kept: bool,
    #[schemars(
        description = "PK14, PK16: the picks the user made in the Pad's `pick` blocks, one per block whose text still matches. `pad.read` of the live Revision only; empty otherwise."
    )]
    #[serde(default)]
    #[specta(optional, type = Vec<PadPick>)]
    pub picks: Vec<PadPick>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "PK14: one recorded pick. `block` names the block as `pick <n>` plus ` under “<heading>”` when a heading is above it."
)]
pub struct PadPick {
    pub block: String,
    pub letter: String,
    pub caption: String,
    pub who: Actor,
    #[schemars(description = "Wall clock of the pick, in milliseconds.")]
    #[specta(type = specta_typescript::Number)]
    pub at: i64,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "PK14, PK15: record the user's pick of one option of a `pick` block, tell the block's Door and the Door of the Pad's Home, and count the Pad's need down. `block` is the block's name (`pick <n>`, then ` under “<heading>”` when a heading is above it) and `body` the note to send."
)]
pub struct PadPickParams {
    pub name: String,
    pub block: String,
    pub letter: String,
    pub body: String,
    #[schemars(
        description = "PK15: Rail ids of the Doors to send to, to retry only those that failed; every Door otherwise."
    )]
    #[serde(default)]
    #[specta(optional, type = Vec<String>)]
    pub only: Option<Vec<String>>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "PK15: where one pick's note went.")]
pub struct PadPickDelivery {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = String)]
    pub error: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "PK14, PK15: the Pad after a pick, and each Door the note went to.")]
pub struct PadPicked {
    pub pad: Pad,
    pub doors: Vec<PadPickDelivery>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "PA1: why an Agent points the user at a Pad.")]
pub struct PadNeed {
    pub kind: PadNeedKind,
    pub why: String,
    pub by: Actor,
    #[schemars(description = "Wall clock of the call, in milliseconds.")]
    #[specta(type = specta_typescript::Number)]
    pub at: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum PadNeedKind {
    #[schemars(description = "A pick block waits on the user.")]
    Pick,
    #[schemars(description = "The user reads it before the Agent goes on.")]
    Read,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "Mark a Pad as needing the user, or clear it with `kind: null`. A Pad has one need; a second call replaces it."
)]
pub struct NeedParams {
    pub name: String,
    pub kind: Option<PadNeedKind>,
    #[schemars(description = "At most 80 characters; ignored when `kind` is null.")]
    #[serde(default)]
    #[specta(optional, type = String)]
    pub why: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "A Pad as `pad.list` replies: every field of [`Pad`] but `text`, so a list's size does not grow with the text (RE8934b). Read the text with `pad.read`."
)]
pub struct PadRow {
    pub incarnation: String,
    pub name: String,
    #[specta(type = specta_typescript::Number)]
    pub updated_at: i64,
    #[specta(type = specta_typescript::Number)]
    pub revision: u64,
    pub home: Option<String>,
    #[serde(default)]
    pub visibility: RailVisibility,
    #[serde(default = "Actor::user")]
    pub creator: Actor,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = PadNeed)]
    pub need: Option<PadNeed>,
    #[serde(default)]
    #[specta(optional, type = bool)]
    pub kept: bool,
}

impl From<Pad> for PadRow {
    fn from(pad: Pad) -> Self {
        let Pad {
            incarnation,
            name,
            text: _,
            updated_at,
            revision,
            home,
            visibility,
            creator,
            written_by: _,
            current: _,
            need,
            kept,
            picks: _,
        } = pad;
        Self {
            incarnation,
            name,
            updated_at,
            revision,
            home,
            visibility,
            creator,
            need,
            kept,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
pub struct KeepParams {
    pub name: String,
    #[serde(default = "kept_by_default")]
    pub kept: bool,
}

fn kept_by_default() -> bool {
    true
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
pub struct ClearedPad {
    pub name: String,
    pub operation: String,
    pub restored: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
pub struct ArchivedPad {
    pub project: String,
    pub operation: String,
    pub incarnation: String,
    pub name: String,
    #[specta(type = specta_typescript::Number)]
    pub updated_at: i64,
    pub home: Option<String>,
    pub home_name: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
pub struct SettleClear {
    pub workstream: Option<String>,
    #[specta(type = specta_typescript::Number)]
    pub at: i64,
    pub kept: u32,
    pub project: String,
    pub pads: Vec<ClearedPad>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "Create a shared Pad. An Agent's Pad starts `internal` unless `visibility` says otherwise; the user's starts `shown`."
)]
pub struct CreateParams {
    pub name: String,
    pub text: Option<String>,
    #[serde(default)]
    #[specta(optional, type = RailVisibility)]
    pub visibility: Option<RailVisibility>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "Set whether the Pads tab folds a Pad. Keeps Revision and `updated_at`.")]
pub struct SetVisibilityParams {
    pub name: String,
    pub visibility: RailVisibility,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
pub struct PadName {
    pub name: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "Read one Pad. The read logs a read Touch unless `touch` is `false`.\n`revision` reads an earlier retained text (P18); `NOT_FOUND` names the current Revision when none matches.\nThe result's `picks` hold the user's recorded choices in the Pad's `pick` blocks; never ask a picked block again."
)]
pub struct PadReadParams {
    pub name: String,
    #[serde(default)]
    #[specta(optional, type = Option<specta_typescript::Number>)]
    pub revision: Option<u64>,
    #[serde(default)]
    #[specta(optional, type = bool)]
    pub touch: Option<bool>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "Rewrite the whole text. Supplied guards are checked in the same write transaction.\n`expectedRevision` mismatch is CONFLICT naming the current Revision.\n`expectedIncarnation` mismatch is CONFLICT; a missing Pad is NOT_FOUND.\nOmitted guards keep name-based current-content semantics."
)]
pub struct WriteParams {
    pub name: String,
    pub text: String,
    #[serde(default, rename = "expectedRevision")]
    #[specta(optional, type = Option<specta_typescript::Number>)]
    pub expected_revision: Option<u64>,
    #[schemars(
        description = "Creation captured with the draft in its original Project. Independent of content Revision."
    )]
    #[serde(default, rename = "expectedIncarnation")]
    #[specta(optional, type = String)]
    pub expected_incarnation: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "Add to the end. Anyone; counts as a write in Provenance.")]
pub struct AppendParams {
    pub name: String,
    pub text: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "Add under a Markdown heading: at the end of its section. Anyone; counts as a write in Provenance (P15).\n`heading` ignores case, runs of whitespace and leading `#`. With `expectedRevision`, the call fails with `CONFLICT` when the Pad's revision differs."
)]
pub struct AppendSectionParams {
    pub name: String,
    pub heading: String,
    pub text: String,
    #[serde(default, rename = "expectedRevision")]
    #[specta(optional, type = Option<specta_typescript::Number>)]
    pub expected_revision: Option<u64>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
pub struct ExportParams {
    pub name: String,
    pub path: String,
    #[schemars(description = "Written to `path` in place of the Pad's text.")]
    #[serde(default)]
    #[specta(optional, type = String)]
    pub text: Option<String>,
    #[schemars(
        description = "Each written to the folder named by `path` without its `.md` suffix, created only when this is non-empty."
    )]
    #[serde(default)]
    #[specta(optional, type = Vec<ExportImage>)]
    pub images: Option<Vec<ExportImage>>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "One image of an export: a plain file name ending `.svg`, and the SVG document."
)]
pub struct ExportImage {
    pub name: String,
    pub svg: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "Project-wide. `true` mirrors every Pad to `pads/<name>.md` in the Project's data folder (N1); the app database stays the source of truth.\n`false` stops mirroring and first imports edits made to those files."
)]
pub struct SetStorageParams {
    pub files: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "Moves a Pad to a Workstream, or to the Project root when `home` is `None`."
)]
pub struct MoveParams {
    pub name: String,
    pub home: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[schemars(
    description = "Rename this exact creation under its captured, exact spelling.\nIncarnations are Project-scoped: submit on the originally captured Project connection.\nMissing name is NOT_FOUND; a changed spelling/incarnation or occupied destination is\nCONFLICT. Refusal changes no text, mirror, Touch or Event. Content Revision is unchanged."
)]
pub struct RenameParams {
    pub name: String,
    pub new_name: String,
    pub expected_incarnation: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "Delete the current Pad, retaining its authoritative state in the same transaction.\nSupply an operation before dispatch to reconcile a lost reply using `pad.getDeletion`.\nReusing an operation with different guards refuses; it never deletes a replacement."
)]
pub struct DeleteParams {
    pub name: String,
    pub operation: crate::agent::OperationKey,
    #[serde(default, rename = "expectedIncarnation")]
    #[specta(optional, type = String)]
    pub expected_incarnation: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "Originating Project and deletion operation; neither grants authority.")]
pub struct DeletionId {
    #[serde(default)]
    pub project: String,
    pub operation: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[schemars(
    description = "Redo a restored deletion in its original Project. The fresh operation key is\nreconciled with pad.getDeletion and equal replay never repeats effects.\nGuards come from an acknowledged Pad read in that Project, not a client snapshot.\nA changed creation, name, Revision or Home is CONFLICT; current deletion authority\nis checked again. Refusal retains both operations and permits retry after repair\nor a fresh acknowledged read. Success retains current authoritative content and\nplacement for pad.restore using the returned operation, including later cycles."
)]
pub struct RedoDeleteParams {
    #[serde(default)]
    pub project: String,
    pub restored_operation: String,
    pub operation: String,
    pub expected_incarnation: String,
    #[specta(type = specta_typescript::Number)]
    pub expected_revision: u64,
    pub expected_home: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "Immutable pre-deletion state plus the durable consumption fact. A replay returns\nthis receipt without repeating effects, even if the restored Pad was edited/deleted."
)]
pub struct Deletion {
    pub project: String,
    pub operation: String,
    pub pad: Pad,
    pub restored: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "Reconcile an unknown deletion on its originating Project connection. Returns\nNOT_FOUND if no operation committed; that is the only safe signal to retry deletion."
)]
pub struct GetDeletionParams {
    pub operation: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[schemars(
    description = "Put this creation before another Pad of the same Home, or last with null `before`.\nA replaced creation, self target or other Home is CONFLICT;\na missing name is NOT_FOUND. Text, Revision, and Home remain unchanged."
)]
pub struct ReorderParams {
    pub name: String,
    pub before: Option<String>,
    pub expected_incarnation: String,
}
