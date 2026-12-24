use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use specta::Type;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "LKS2: one server an Agent named in a reply that one of its processes listens for now. `url` is the\nlast address named for its port, path and query included; `name` is the reply's Markdown link text."
)]
pub struct LiveServer {
    pub url: String,
    pub name: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "The `agent.servers` event: Agent `id` now has `servers` running.")]
pub struct ServersEvent {
    pub id: String,
    pub servers: Vec<LiveServer>,
}
