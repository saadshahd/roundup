//! Pads: shared markdown notes belonging to a Home.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::Actor;
use crate::agent::RailVisibility;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
pub struct Pad {
    /// Opaque never-reused creation identity within this Project; retain the Project too.
    pub incarnation: String,
    pub name: String,
    pub text: String,
    #[specta(type = specta_typescript::Number)]
    pub updated_at: i64,
    /// 1 at creation, plus one with each change to `text` (P15).
    #[specta(type = specta_typescript::Number)]
    pub revision: u64,
    /// The Rail id of the Workstream the Pad belongs to, or `None` for the Project root (P12).
    pub home: Option<String>,
    /// `internal` Pads fold on the Pads tab (P7499a); nothing else treats them differently.
    #[serde(default)]
    pub visibility: RailVisibility,
    /// LH19: who made the Pad. A Pad from before the Daemon kept it reads as the user's.
    #[serde(default = "Actor::user")]
    pub creator: Actor,
    /// P18: on `pad.read {revision}` only, the Actor of the call that produced that Revision's text.
    #[serde(default, rename = "writtenBy", skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = Actor)]
    pub written_by: Option<Actor>,
    /// P18: on `pad.read {revision}` only, whether that Revision is the live one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = bool)]
    pub current: Option<bool>,
    /// PA1: what the Agent wants of the user on this Pad; `None` when nothing is waiting.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = PadNeed)]
    pub need: Option<PadNeed>,
    /// PA9: the user or an Agent keeps the Pad, so a settled Workstream's clear leaves it.
    #[serde(default)]
    #[specta(optional, type = bool)]
    pub kept: bool,
}

/// PA1: why an Agent points the user at a Pad.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
pub struct PadNeed {
    pub kind: PadNeedKind,
    pub why: String,
    pub by: Actor,
    /// Wall clock of the call, in milliseconds.
    #[specta(type = specta_typescript::Number)]
    pub at: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum PadNeedKind {
    /// A pick block waits on the user.
    Pick,
    /// The user reads it before the Agent goes on.
    Read,
}

/// Mark a Pad as needing the user, or clear it with `kind: null`. A Pad has one need; a second call replaces it.
#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
pub struct NeedParams {
    pub name: String,
    pub kind: Option<PadNeedKind>,
    /// At most 80 characters; ignored when `kind` is null.
    #[serde(default)]
    #[specta(optional, type = String)]
    pub why: Option<String>,
}

/// A Pad as `pad.list` replies: every field of [`Pad`] but `text`, so a list's size does not grow with the text (RE8934b). Read the text with `pad.read`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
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

/// PA9: keep a Pad, or let it go with `kept: false`. Anyone may call it; Revision and `updated_at` stay.
#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
pub struct KeepParams {
    pub name: String,
    pub kept: bool,
}

/// PA11: one Pad a settle clear removed, as the App restores it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
pub struct ClearedPad {
    pub name: String,
    /// The `pad.restore` operation of this Pad's retained deletion.
    pub operation: String,
    pub restored: bool,
}

/// PA11: the latest settle clear of one Workstream.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
pub struct SettleClear {
    /// The Rail id of the Workstream.
    pub workstream: String,
    /// Wall clock of the clear, in milliseconds.
    #[specta(type = specta_typescript::Number)]
    pub at: i64,
    /// Pads of that Workstream the user had kept, which stayed.
    pub kept: u32,
    /// The Project the retained deletions belong to, for `pad.restore`.
    pub project: String,
    pub pads: Vec<ClearedPad>,
}

/// Create a shared Pad. An Agent's Pad starts `internal` unless `visibility` says otherwise; the user's starts `shown`.
#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
pub struct CreateParams {
    pub name: String,
    pub text: Option<String>,
    #[serde(default)]
    #[specta(optional, type = RailVisibility)]
    pub visibility: Option<RailVisibility>,
}

/// Set whether the Pads tab folds a Pad. Keeps Revision and `updated_at`.
#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
pub struct SetVisibilityParams {
    pub name: String,
    pub visibility: RailVisibility,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
pub struct PadName {
    pub name: String,
}

/// Read one Pad. The read logs a read Touch unless `touch` is `false`.
/// `revision` reads an earlier retained text (P18); `NOT_FOUND` names the current Revision when none matches.
#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
pub struct PadReadParams {
    pub name: String,
    #[serde(default)]
    #[specta(optional, type = Option<specta_typescript::Number>)]
    pub revision: Option<u64>,
    #[serde(default)]
    #[specta(optional, type = bool)]
    pub touch: Option<bool>,
}

/// Rewrite the whole text. Supplied guards are checked in the same write transaction.
/// `expectedRevision` mismatch is CONFLICT naming the current Revision.
/// `expectedIncarnation` mismatch is CONFLICT; a missing Pad is NOT_FOUND.
/// Omitted guards keep name-based current-content semantics.
#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
pub struct WriteParams {
    pub name: String,
    pub text: String,
    #[serde(default, rename = "expectedRevision")]
    #[specta(optional, type = Option<specta_typescript::Number>)]
    pub expected_revision: Option<u64>,
    /// Creation captured with the draft in its original Project. Independent of content Revision.
    #[serde(default, rename = "expectedIncarnation")]
    #[specta(optional, type = String)]
    pub expected_incarnation: Option<String>,
}

/// Add to the end. Anyone; counts as a write in Provenance.
#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
pub struct AppendParams {
    pub name: String,
    pub text: String,
}

/// Add under a Markdown heading: at the end of its section. Anyone; counts as a write in Provenance (P15).
/// `heading` ignores case, runs of whitespace and leading `#`. With `expectedRevision`, the call fails with `CONFLICT` when the Pad's revision differs.
#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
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
    /// Written to `path` in place of the Pad's text.
    #[serde(default)]
    #[specta(optional, type = String)]
    pub text: Option<String>,
    /// Each written to the folder named by `path` without its `.md` suffix, created only when this is non-empty.
    #[serde(default)]
    #[specta(optional, type = Vec<ExportImage>)]
    pub images: Option<Vec<ExportImage>>,
}

/// One image of an export: a plain file name ending `.svg`, and the SVG document.
#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
pub struct ExportImage {
    pub name: String,
    pub svg: String,
}

/// Project-wide. `true` mirrors every Pad to `pads/<name>.md` in the Project's data folder (N1); the app database stays the source of truth.
/// `false` stops mirroring and first imports edits made to those files.
#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
pub struct SetStorageParams {
    pub files: bool,
}

/// Moves a Pad to a Workstream, or to the Project root when `home` is `None`.
#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
pub struct MoveParams {
    pub name: String,
    pub home: Option<String>,
}

/// Rename this exact creation under its captured, exact spelling.
/// Incarnations are Project-scoped: submit on the originally captured Project connection.
/// Missing name is NOT_FOUND; a changed spelling/incarnation or occupied destination is
/// CONFLICT. Refusal changes no text, mirror, Touch or Event. Content Revision is unchanged.
#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RenameParams {
    pub name: String,
    pub new_name: String,
    pub expected_incarnation: String,
}

/// Delete the current Pad, retaining its authoritative state in the same transaction.
/// Supply an operation before dispatch to reconcile a lost reply using `pad.getDeletion`.
/// Reusing an operation with different guards refuses; it never deletes a replacement.
#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
pub struct DeleteParams {
    pub name: String,
    pub operation: crate::agent::OperationKey,
    #[serde(default, rename = "expectedIncarnation")]
    #[specta(optional, type = String)]
    pub expected_incarnation: Option<String>,
}

/// Originating Project and deletion operation; neither grants authority.
#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
pub struct DeletionId {
    pub project: String,
    pub operation: String,
}

/// Redo a restored deletion in its original Project. The fresh operation key is
/// reconciled with pad.getDeletion and equal replay never repeats effects.
/// Guards come from an acknowledged Pad read in that Project, not a client snapshot.
/// A changed creation, name, Revision or Home is CONFLICT; current deletion authority
/// is checked again. Refusal retains both operations and permits retry after repair
/// or a fresh acknowledged read. Success retains current authoritative content and
/// placement for pad.restore using the returned operation, including later cycles.
#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RedoDeleteParams {
    pub project: String,
    pub restored_operation: String,
    pub operation: String,
    pub expected_incarnation: String,
    #[specta(type = specta_typescript::Number)]
    pub expected_revision: u64,
    pub expected_home: Option<String>,
}

/// Immutable pre-deletion state plus the durable consumption fact. A replay returns
/// this receipt without repeating effects, even if the restored Pad was edited/deleted.
#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
pub struct Deletion {
    pub project: String,
    pub operation: String,
    pub pad: Pad,
    pub restored: bool,
}

/// Reconcile an unknown deletion on its originating Project connection. Returns
/// NOT_FOUND if no operation committed; that is the only safe signal to retry deletion.
#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
pub struct GetDeletionParams {
    pub operation: String,
}

/// Put this creation before another Pad of the same Home, or last with null `before`.
/// User only. A replaced creation, self target or other Home is CONFLICT;
/// a missing name is NOT_FOUND. Text, Revision, and Home remain unchanged.
#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ReorderParams {
    pub name: String,
    pub before: Option<String>,
    pub expected_incarnation: String,
}
