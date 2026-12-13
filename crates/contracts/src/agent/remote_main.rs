use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use specta::Type;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(tag = "kind", rename_all = "lowercase")]
#[schemars(
    description = "Whether the remote's main has commits the repository has not fetched (U7693a)."
)]
pub enum RemoteMain {
    #[schemars(
        description = "No `origin`, or no `origin/HEAD`: the comparison reads the local default branch."
    )]
    None,
    Current,
    Moved,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "What `agent.fetchRemoteMain` brought onto the remote's main (U7693b).")]
pub struct FetchedMain {
    pub commits: u32,
}
