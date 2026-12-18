use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use specta::Type;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "AMG13: a program an Agent left that the guard stopped or tried to stop.")]
pub struct Program {
    #[schemars(description = "The program that holds the port, else the tree's first process.")]
    pub name: String,
    #[schemars(description = "The lowest TCP port the program listens on.")]
    pub port: Option<u16>,
    #[schemars(description = "The user the program runs as.")]
    pub user: String,
    #[schemars(description = "The Agent's Rail id.")]
    pub agent: String,
    #[schemars(description = "Every process of the program's tree that still runs.")]
    pub pids: Vec<u32>,
}
