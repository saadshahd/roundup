use super::*;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "lowercase")]
#[schemars(description = "A8666b: whether a Card ask still waits on the user.")]
pub enum CardAskState {
    #[default]
    Open,
    Done,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "A Card ask: the user's words, where it is and its proof when it has one, as the card holds them."
)]
pub struct CardAsk {
    pub ask: String,
    #[serde(default, rename = "where", skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = String)]
    pub where_: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = String)]
    pub proof: Option<String>,
    #[schemars(
        description = "A8666b: `done` once it has proof or every Issue and PR its `where` names has finished."
    )]
    #[serde(default)]
    pub state: CardAskState,
}
