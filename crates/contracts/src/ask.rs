use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::agent::RailNode;

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
pub struct Ask {
    pub id: String,
    pub text: String,
    #[specta(type = specta_typescript::BigInt)]
    pub at: i64,
    pub parts: Vec<AskPart>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = String)]
    pub submission: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
pub struct AskPart {
    pub text: String,
    pub placement: Placement,
    pub state: State,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = String)]
    pub reason: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Placement {
    Routed {
        workstream: String,
        #[schemars(
            description = "U6271a: the open Project the Workstream belongs to, when the Placement call named it."
        )]
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[specta(optional, type = String)]
        project: Option<String>,
    },
    New {
        title: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[specta(optional, type = String)]
        workstream: Option<String>,
        #[schemars(description = "U6271a: the open Project the new Workstream starts in.")]
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[specta(optional, type = String)]
        project: Option<String>,
    },
    Unclear {
        question: String,
        candidates: Vec<String>,
    },
    #[schemars(
        description = "EP19: delivered to the Extension's Mode `extension` (its Rail node id), not placed by a model."
    )]
    Extension {
        extension: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[specta(optional, type = String)]
        item: Option<String>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum State {
    Placing,
    Waiting,
    Queued,
    Typed,
    Failed,
    Dropped,
}

#[derive(Deserialize, Type, JsonSchema)]
pub struct SendParams {
    pub text: String,
    #[specta(optional, type = String)]
    pub submission: Option<String>,
    #[specta(optional, type = String)]
    pub workstream: Option<String>,
    #[serde(default)]
    #[specta(optional, type = String)]
    pub project: Option<String>,
    #[serde(default)]
    #[specta(optional)]
    pub parts: Option<Vec<PlacedPart>>,
    #[serde(default)]
    #[specta(optional)]
    pub projects: Option<Vec<ProjectTree>>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "U6271a: one checked span of an Ask with the Placement it received.")]
pub struct PlacedPart {
    pub text: String,
    pub placement: Placement,
}

#[derive(Deserialize, Type, JsonSchema)]
#[schemars(
    description = "U6271a: an open Project's name and its complete `rail.tree`, supplied by the App."
)]
pub struct ProjectTree {
    pub name: String,
    pub tree: Vec<RailNode>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "A8048: the model's guess at the owner's next Ask; `None` when the call failed or wrote nothing."
)]
pub struct Guess {
    pub text: Option<String>,
}

#[derive(Deserialize, Type, JsonSchema)]
pub struct PlaceParams {
    pub text: String,
    pub projects: Vec<ProjectTree>,
    #[serde(default)]
    #[specta(optional, type = String)]
    pub project: Option<String>,
}

#[derive(Deserialize, Type, JsonSchema)]
pub struct PickParams {
    pub id: String,
    #[specta(type = specta_typescript::Number)]
    pub part: usize,
    pub target: Target,
}

#[derive(Deserialize, Type, JsonSchema)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Target {
    Workstream {
        id: String,
    },
    New {
        #[specta(optional, type = String)]
        title: Option<String>,
    },
    Drop,
}
