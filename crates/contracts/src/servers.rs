use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use specta::Type;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "LKS2: one server an Agent named in a reply and one of its own processes listens for: the last address it wrote for the port, and the reply's link text when it had one."
)]
pub struct Server {
    pub url: String,
    pub name: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "An Agent's server list, what `agent.servers` returns.")]
pub struct ServerList {
    pub servers: Vec<Server>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "The `agent.servers` event: Agent `id` now holds `list`.")]
pub struct ServersEvent {
    pub id: String,
    pub list: ServerList,
}
