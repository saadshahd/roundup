use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use specta::Type;

pub const MAX_CHOOSE_ITEMS: usize = 20;
pub const MAX_CHOOSE_CHOICES: usize = 24;
pub const MAX_CHOOSE_REASON: usize = 120;
pub const MAX_CHOOSE_ASK_TEXT: usize = 600;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "HU201: one item to choose for: a `text`, or the `ask` id `history.read` returned (needs the capability `history`). Exactly one of the two."
)]
pub struct ChooseItem {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    pub ask: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "HU201: `models.choose`: a small model picks one of `choices` for each of `items` (at most 20 items and 24 choices), or none when it cannot tell."
)]
pub struct ChooseParams {
    pub question: String,
    pub choices: Vec<String>,
    pub items: Vec<ChooseItem>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "HU201: the choice for one item, none when the model could not tell; `reason` is at most 120 characters and absent for an ask item."
)]
pub struct ChooseAnswer {
    pub choice: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    pub reason: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "kebab-case")]
#[schemars(
    description = "HU201: `answered`, `failed` (the engine call failed twice; every item has no choice) or `no-engine` (neither engine is signed in; no call was made)."
)]
pub enum ChooseStatus {
    Answered,
    Failed,
    NoEngine,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "HU201: one answer for each item in order, the engine that answered and how many engine calls it took, retries included."
)]
pub struct Choose {
    pub answers: Vec<ChooseAnswer>,
    pub status: ChooseStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    pub engine: Option<String>,
    pub calls: u32,
}
