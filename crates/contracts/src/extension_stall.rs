use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use specta::Type;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "kebab-case")]
#[schemars(description = "Why an Agent is stalled, in a `stalled` `agent` frame (HU140).")]
pub enum StallCause {
    #[schemars(description = "The first-prompt bound passed with no signal.")]
    NeverStarted,
    #[schemars(description = "The bound passed with a startup question and no signal.")]
    AskingAtStartup,
    #[schemars(description = "Ten awake minutes with no signal and no running tool.")]
    Quiet,
    #[schemars(description = "Waiting, with ten awake minutes of no hook signal.")]
    Waiting,
}
