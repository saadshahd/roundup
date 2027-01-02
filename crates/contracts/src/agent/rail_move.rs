use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use specta::Type;

use super::{Pin, RailNode, SpawnRole};
use crate::pad::Pad;
use crate::todo::{Comment, Todo};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
pub struct MoveToProjectParams {
    #[serde(deserialize_with = "crate::agent::agent_id::deserialize")]
    #[schemars(schema_with = "crate::agent::agent_id::schema")]
    #[specta(type = String)]
    pub id: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "MC89: the Agent to move, and the Machine it moves to; `None` is this Mac."
)]
pub struct MoveToMachineParams {
    #[serde(deserialize_with = "crate::agent::agent_id::deserialize")]
    #[schemars(schema_with = "crate::agent::agent_id::schema")]
    #[specta(type = String)]
    pub id: String,
    pub machine: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
pub struct MovedConversation {
    pub session: String,
    pub records: String,
    pub source: String,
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
    #[serde(default)]
    pub todos: Vec<MovedTodo>,
    #[serde(default)]
    pub pads: Vec<Pad>,
    #[serde(default)]
    pub stays: Vec<Stays>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
pub struct MovedTodo {
    pub todo: Todo,
    pub comments: Vec<Comment>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
pub struct Stays {
    pub title: String,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
pub struct MovedTodoId {
    pub from: u32,
    pub to: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
pub struct MovedPadName {
    pub from: String,
    pub to: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
pub struct MovedId {
    pub from: String,
    pub to: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
pub struct RailMoved {
    pub ids: Vec<MovedId>,
    pub todos: Vec<MovedTodoId>,
    pub pads: Vec<MovedPadName>,
    pub notes: Vec<String>,
    pub stays: Vec<Stays>,
}
