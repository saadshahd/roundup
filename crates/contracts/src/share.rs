use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::Kind;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "`share.start`: shares `workstream` (a Rail id), or returns the live Share link when it is already shared."
)]
pub struct StartShareParams {
    pub workstream: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "The Share link of a shared Workstream. It admits nobody; a person who holds it may knock until `expires_at` or `share.revoke`."
)]
pub struct ShareLink {
    pub workstream: String,
    #[schemars(description = "The Tailcat address a Knock dials, ending in the link id.")]
    pub address: String,
    #[schemars(
        description = "Milliseconds since the Unix epoch after which the link takes no new Knock."
    )]
    #[specta(type = specta_typescript::Number)]
    pub expires_at: i64,
    pub revoked: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "`share.revoke` and `share.stop`: names the shared Workstream.")]
pub struct ShareParams {
    pub workstream: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "`share.relay` and `share.setRelay`: the relay URL of Settings → Sharing; empty means Tailscale's free relays."
)]
pub struct ShareRelay {
    pub relay: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "kebab-case")]
#[schemars(description = "Where a Knock stands.")]
pub enum KnockState {
    #[schemars(description = "The person has not yet proved their GitHub login.")]
    Proving,
    #[schemars(description = "Proved; waits for the owner to compare the Knock words and decide.")]
    Waiting,
    Accepted,
    Denied,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "One person's request through a Share link.")]
pub struct Knock {
    pub id: String,
    pub workstream: String,
    #[schemars(
        description = "The GitHub login the person proved, lower case; `None` until `share.prove`."
    )]
    pub login: Option<String>,
    #[schemars(
        description = "The 4 words both screens show, in order; `None` until `share.prove`."
    )]
    pub words: Option<Vec<String>>,
    #[schemars(
        description = "The `SHA256:` fingerprint of the ssh key GitHub lists for the login, which signed the Knock; `None` until `share.prove`."
    )]
    pub fingerprint: Option<String>,
    pub state: KnockState,
    #[specta(type = specta_typescript::Number)]
    pub at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "`share.knocks`: the Knocks of one shared Workstream, at most 20 waiting."
)]
pub struct Knocks {
    pub knocks: Vec<Knock>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "`share.accept` and `share.deny`: the owner's attested decision on one Knock."
)]
pub struct DecideParams {
    pub knock: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "`share.remove`: cuts one Guest off at their next call.")]
pub struct RemoveGuestParams {
    pub workstream: String,
    pub login: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "`share.knock`: a person's request through the Share link `link`.")]
pub struct KnockParams {
    pub link: String,
    #[schemars(
        description = "The Tailcat node key of the knocking Mac, which the owner's Mac binds the Guest to."
    )]
    pub nodekey: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "What `share.knock` answers: a one-time nonce the person signs with the ssh key GitHub lists for them."
)]
pub struct KnockChallenge {
    pub knock: String,
    pub nonce: String,
    #[schemars(description = "The shared Workstream's id, which the signed message names.")]
    pub workstream: String,
    #[schemars(description = "The owner's key, which the signed message names.")]
    pub owner_key: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "`share.prove`: the signature of the nonce and the GitHub login it claims."
)]
pub struct ProveParams {
    pub knock: String,
    pub login: String,
    pub signature: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "`share.join`: a Guest's call on a later connection; the owner's Mac checks the nodekey and that GitHub still lists the key."
)]
pub struct JoinParams {
    pub workstream: String,
    pub login: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "A row of the owner's Agents as a Guest sees it: status only, no Terminal."
)]
pub struct GuestAgent {
    pub name: String,
    pub status: Kind,
    #[schemars(description = "The GitHub login of the person whose Agent this is.")]
    pub login: String,
    #[schemars(description = "The name of the Mac the Agent runs on.")]
    pub mac: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "`share.agents`: replaces the set of rows the calling Mac publishes.")]
pub struct PublishAgentsParams {
    pub workstream: String,
    pub agents: Vec<GuestAgent>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "What `share.join` answers: the shared Workstream as the Guest sees it.")]
pub struct ShareSnapshot {
    pub workstream: String,
    pub name: String,
    pub owner: String,
    pub agents: Vec<GuestAgent>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "`share.open`: a Guest's own App opens a Share link on their Mac.")]
pub struct OpenParams {
    pub link: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "`share.edit`: one Pad, Todo or Message call a Guest's App makes on the owner's Mac through `link`."
)]
pub struct EditParams {
    pub link: String,
    #[schemars(description = "The owner's method: `pad.*`, `todo.*` or `message.send`.")]
    pub method: String,
    #[specta(type = specta_typescript::Unknown)]
    pub params: serde_json::Value,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "What `share.edit` answers: the owner's Daemon's own result for the call."
)]
pub struct Edited {
    #[specta(type = specta_typescript::Unknown)]
    pub result: serde_json::Value,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "kebab-case")]
#[schemars(description = "Where a Guest's Knock stands on their own Mac.")]
pub enum OpenState {
    #[schemars(
        description = "Finding the GitHub login and ssh key, dialling the owner's Mac and proving the login."
    )]
    Proving,
    #[schemars(description = "Proved; waits for the owner to compare the Knock words and decide.")]
    Waiting,
    Accepted,
    Denied,
    Cancelled,
    #[schemars(description = "The Knock could not go on; `cause` says why.")]
    Failed,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "What `share.open` and `share.withdraw` answer: the Guest's Knock through one Share link."
)]
pub struct OpenKnock {
    pub link: String,
    #[schemars(
        description = "The ssh public key that signed the proof; `None` until one is chosen."
    )]
    pub key: Option<String>,
    #[schemars(description = "The 4 words both screens show; `None` until the proof is sent.")]
    pub words: Option<Vec<String>>,
    pub state: OpenState,
    #[schemars(description = "Why the Knock is denied, cancelled or failed.")]
    pub cause: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "What `share.copy` answers: the joined Guest's copy of the shared Workstream, as last pushed."
)]
pub struct ShareCopy {
    #[schemars(description = "Each Agent row names the Mac it runs on.")]
    pub snapshot: ShareSnapshot,
    #[schemars(
        description = "Milliseconds since the Unix epoch, on this Mac's clock, when the owner's last push arrived."
    )]
    #[specta(type = specta_typescript::Number)]
    pub at: i64,
    #[schemars(description = "Whether the Link to the owner's Mac is up.")]
    pub up: bool,
}
