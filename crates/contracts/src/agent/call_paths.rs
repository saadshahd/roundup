use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use specta::Type;

use super::{CompareTarget, OwnedGroupKey};

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(
    description = "`agent.callPaths` params (CP1): without `language` the reply lists the languages."
)]
pub struct CallPathsParams {
    #[serde(deserialize_with = "crate::agent::agent_id::deserialize")]
    #[schemars(schema_with = "crate::agent::agent_id::schema")]
    #[specta(type = String)]
    pub id: String,
    #[serde(default)]
    #[specta(optional, type = CompareTarget)]
    pub to: CompareTarget,
    #[schemars(
        description = "U7955a: read the checkout of this owned group instead of the Worktree (see `CompareFileParams`)."
    )]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = OwnedGroupKey)]
    pub group: Option<OwnedGroupKey>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = String)]
    pub language: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "The server found for a language: `name` and `version` when `found`, else `cause`."
)]
pub struct ServerLookup {
    pub found: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = String)]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = String)]
    pub version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = CallPathCause)]
    pub cause: Option<CallPathCause>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "Why a language has no answer: `kind` is `notInstalled`, `predates`, `noCallHierarchy`,\n`timeout` or `error`; `detail` says it in words."
)]
pub struct CallPathCause {
    pub kind: String,
    pub detail: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "One language the changed files hold (CP1).")]
pub struct LanguageRow {
    pub language: String,
    pub files: u32,
    pub server: ServerLookup,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "Lines `start` to `end` of a file, 1-based and inclusive.")]
pub struct LineSpan {
    pub start: u32,
    pub end: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "lowercase")]
#[schemars(
    description = "`added` (new side only), `removed` (old side only), `changed` (both sides) or, for a call,\n`unchanged` (both sides, off a changed line)."
)]
pub enum CallStatus {
    Added,
    Removed,
    Changed,
    Unchanged,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "A changed symbol (CP2). `key` is `path#containers#name#kind`, never a line."
)]
pub struct ChangedSymbol {
    pub key: String,
    pub name: String,
    pub kind: String,
    pub path: String,
    pub old: Option<LineSpan>,
    pub new: Option<LineSpan>,
    pub status: CallStatus,
    pub callable: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "One call of a changed function (CP3), keyed by the other function's symbol key."
)]
pub struct Call {
    pub key: String,
    pub name: String,
    pub kind: String,
    pub path: String,
    pub status: CallStatus,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "The calls of one changed function: `outgoing` in call-site order, `incoming` without its\nunchanged calls, which `incoming_unchanged` counts."
)]
pub struct FunctionCalls {
    pub key: String,
    pub outgoing: Vec<Call>,
    pub incoming: Vec<Call>,
    pub incoming_unchanged: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "A node of a flow's tree (CP4): a changed function a call reaches, `cycle` when it repeats\nan ancestor and so ends there."
)]
pub struct FlowNode {
    pub key: String,
    pub status: CallStatus,
    pub cycle: bool,
    pub calls: Vec<FlowNode>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "One entry point (a changed function with no changed caller) and what it calls (CP4)."
)]
pub struct Flow {
    pub entry: String,
    pub tree: FlowNode,
    pub capped: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(untagged)]
#[schemars(
    description = "What `agent.callPaths` returns (CP1): the languages, or one language's answer."
)]
pub enum CallPaths {
    Languages(Languages),
    Answer(CallPathsAnswer),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
pub struct Languages {
    pub languages: Vec<LanguageRow>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum CallPathsAnswer {
    #[serde(rename_all = "camelCase")]
    Done {
        symbols: Vec<ChangedSymbol>,
        calls: Vec<FunctionCalls>,
        flows: Vec<Flow>,
        capped: bool,
        old_side_resolved_through_new_dependencies: bool,
        #[schemars(
            description = "RA4: what the server could not resolve, `macroGenerated` when its build scripts\nand proc macros were off."
        )]
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        unresolved: Vec<String>,
        #[schemars(description = "RA4: `outgoing` when incoming calls were not read.")]
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[specta(optional, type = String)]
        directions: Option<String>,
    },
    NoServer {
        cause: CallPathCause,
    },
    Failed {
        cause: CallPathCause,
    },
}
