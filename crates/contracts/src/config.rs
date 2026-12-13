use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use specta::Type;
use std::collections::BTreeMap;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "What the last good `look.json` and `keys.json` hold. `look` keys are `mode`, `interfaceScale`,\n`fontFamily`, `fontSize` and `color.<token>`; `keys` is `{ \"<action name>\": \"<press>\" }`."
)]
pub struct ConfigState {
    pub look: BTreeMap<String, String>,
    pub keys: BTreeMap<String, String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "MC40, MC41: a refused file; `cause` names the key.")]
pub struct ConfigProblem {
    pub file: String,
    pub cause: String,
}
