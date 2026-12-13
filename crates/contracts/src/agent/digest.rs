use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use specta::Type;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "B19: what a Door is told about one child. `last` is one line, `todos` counts the open Todos\nwhose Home is the child, and `pads` names the child's Pads written since the previous envelope."
)]
pub struct DigestEntry {
    pub name: String,
    pub kind: crate::Kind,
    #[schemars(
        description = "AL1: the child's link (`roundup://agent/<id>?project=<key>`, LK1), which the Door gives the user."
    )]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = String)]
    pub link: Option<String>,
    pub last: String,
    pub todos: u32,
    pub pads: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(untagged)]
#[schemars(
    description = "B20: one item of `agent.digest`'s `children`: a child's entry, or the last item `{more: n}` when\nthe Door has more children than the result holds."
)]
pub enum DigestItem {
    Child(DigestEntry),
    More { more: u32 },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "What `agent.digest` returns (B20).")]
pub struct Digest {
    pub children: Vec<DigestItem>,
}
