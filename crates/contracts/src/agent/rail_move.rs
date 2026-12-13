use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use specta::Type;

use super::{Pin, RailNode, SpawnRole};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
pub struct MoveToProjectParams {
    pub id: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
pub struct MovedConversation {
    pub session: String,
    pub records: String,
    #[serde(default)]
    #[specta(optional)]
    pub yolo: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type, JsonSchema)]
pub struct MovedNode {
    pub node: RailNode,
    #[serde(default)]
    #[specta(optional)]
    pub conversation: Option<MovedConversation>,
    #[serde(default)]
    #[specta(optional)]
    pub saved_work: bool,
    #[serde(default)]
    #[specta(optional)]
    pub role: Option<SpawnRole>,
    #[serde(default)]
    #[specta(optional)]
    pub spawner: Option<String>,
    #[serde(default)]
    #[specta(optional)]
    pub spawn_prompt: Option<String>,
    #[serde(default)]
    #[specta(optional)]
    pub pin: Option<Pin>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type, JsonSchema)]
pub struct RailMove {
    pub from_dir: String,
    pub nodes: Vec<MovedNode>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
pub struct MovedId {
    pub from: String,
    pub to: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
pub struct RailMoved {
    pub ids: Vec<MovedId>,
    pub notes: Vec<String>,
}
