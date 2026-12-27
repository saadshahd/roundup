use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use specta::Type;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(
    description = "PH1, OE10: the switch \"Answer from your phone\", or Terminal views on a phone."
)]
pub struct PhoneSwitch {
    pub on: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "PH2: what Add a phone shows.")]
pub struct PhoneAdd {
    #[schemars(description = "The one-time Sign in code, good until used or Add a phone closes.")]
    pub sign_in_code: String,
    #[schemars(
        description = "The address the one QR code holds: the steps page, with the code in its fragment."
    )]
    pub sign_in_url: String,
    #[schemars(description = "The certificate's SHA-256 fingerprint.")]
    pub fingerprint: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "PH2, PH8: the Agent a phone has open.")]
pub struct PhoneOpen {
    #[schemars(description = "The Agent's Rail id.")]
    pub agent: String,
    #[schemars(description = "The Agent's Rail name.")]
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "PH2: one signed-in phone.")]
pub struct PhoneSession {
    pub id: u32,
    #[schemars(description = "What the phone calls itself.")]
    pub name: String,
    pub open: Option<PhoneOpen>,
    #[schemars(description = "Seconds since the phone was last seen.")]
    pub last_seen_secs: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "PH8: a phone that has an Agent's Terminal open.")]
pub struct PhoneLook {
    pub phone: u32,
    #[schemars(description = "The phone's name, for the tooltip \"Open on <phone>\".")]
    pub name: String,
    #[schemars(description = "The Agent's Rail id.")]
    pub agent: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(
    description = "PH2, PH8: names one signed-in phone, to sign it out or to disconnect it."
)]
pub struct PhoneId {
    pub id: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(description = "PH9: No phone access on one node.")]
pub struct NoPhoneAccess {
    #[schemars(description = "The node's Rail id.")]
    pub node: String,
    pub on: bool,
}
