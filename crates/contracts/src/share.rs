//! SH1: sharing one Workstream with Guests. The owner's App calls `share.start`, `share.revoke`,
//! `share.stop`, `share.knocks`, `share.accept`, `share.deny` and `share.remove`; a person with the
//! Share link calls `share.knock` and `share.prove`; a Guest's own App calls `share.open`, `share.withdraw`,
//! `share.copy` and `share.edit`; a Guest's Daemon calls `share.join` and `share.agents`.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::Kind;

/// `share.start`: shares `workstream` (a Rail id), or returns the live Share link when it is already shared.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
pub struct StartShareParams {
    pub workstream: String,
}

/// The Share link of a shared Workstream. It admits nobody; a person who holds it may knock until `expires_at` or `share.revoke`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
pub struct ShareLink {
    pub workstream: String,
    /// The Tailcat address a Knock dials, ending in the link id.
    pub address: String,
    /// Milliseconds since the Unix epoch after which the link takes no new Knock.
    #[specta(type = specta_typescript::Number)]
    pub expires_at: i64,
    pub revoked: bool,
}

/// `share.revoke` and `share.stop`: names the shared Workstream.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
pub struct ShareParams {
    pub workstream: String,
}

/// `share.relay` and `share.setRelay`: the relay URL of Settings → Sharing; empty means Tailscale's free relays.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
pub struct ShareRelay {
    pub relay: String,
}

/// Where a Knock stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum KnockState {
    /// The person has not yet proved their GitHub login.
    Proving,
    /// Proved; waits for the owner to compare the Knock words and decide.
    Waiting,
    Accepted,
    Denied,
}

/// One person's request through a Share link.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
pub struct Knock {
    pub id: String,
    pub workstream: String,
    /// The GitHub login the person proved, lower case; `None` until `share.prove`.
    pub login: Option<String>,
    /// The 4 words both screens show, in order; `None` until `share.prove`.
    pub words: Option<Vec<String>>,
    /// The `SHA256:` fingerprint of the ssh key GitHub lists for the login, which signed the Knock; `None` until `share.prove`.
    pub fingerprint: Option<String>,
    pub state: KnockState,
    #[specta(type = specta_typescript::Number)]
    pub at: i64,
}

/// `share.knocks`: the Knocks of one shared Workstream, at most 20 waiting.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
pub struct Knocks {
    pub knocks: Vec<Knock>,
}

/// `share.accept` and `share.deny`: the owner's attested decision on one Knock.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
pub struct DecideParams {
    pub knock: String,
}

/// `share.remove`: cuts one Guest off at their next call.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
pub struct RemoveGuestParams {
    pub workstream: String,
    pub login: String,
}

/// `share.knock`: a person's request through the Share link `link`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
pub struct KnockParams {
    pub link: String,
    /// The Tailcat node key of the knocking Mac, which the owner's Mac binds the Guest to.
    pub nodekey: String,
}

/// What `share.knock` answers: a one-time nonce the person signs with the ssh key GitHub lists for them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
pub struct KnockChallenge {
    pub knock: String,
    pub nonce: String,
    /// The shared Workstream's id, which the signed message names.
    pub workstream: String,
    /// The owner's key, which the signed message names.
    pub owner_key: String,
}

/// `share.prove`: the signature of the nonce and the GitHub login it claims.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
pub struct ProveParams {
    pub knock: String,
    pub login: String,
    pub signature: String,
}

/// `share.join`: a Guest's call on a later connection; the owner's Mac checks the nodekey and that GitHub still lists the key.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
pub struct JoinParams {
    pub workstream: String,
    pub login: String,
}

/// A row of the owner's Agents as a Guest sees it: status only, no Terminal.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
pub struct GuestAgent {
    pub name: String,
    pub status: Kind,
    /// The GitHub login of the person whose Agent this is.
    pub login: String,
    /// The name of the Mac the Agent runs on.
    pub mac: String,
}

/// `share.agents`: replaces the set of rows the calling Mac publishes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
pub struct PublishAgentsParams {
    pub workstream: String,
    pub agents: Vec<GuestAgent>,
}

/// What `share.join` answers: the shared Workstream as the Guest sees it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
pub struct ShareSnapshot {
    pub workstream: String,
    pub name: String,
    pub owner: String,
    pub agents: Vec<GuestAgent>,
}

/// `share.open`: a Guest's own App opens a Share link on their Mac.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
pub struct OpenParams {
    pub link: String,
}

/// `share.edit`: one Pad, Todo or Message call a Guest's App makes on the owner's Mac through `link`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type, JsonSchema)]
pub struct EditParams {
    pub link: String,
    /// The owner's method: `pad.*`, `todo.*` or `message.send`.
    pub method: String,
    #[specta(type = specta_typescript::Unknown)]
    pub params: serde_json::Value,
}

/// What `share.edit` answers: the owner's Daemon's own result for the call.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type, JsonSchema)]
pub struct Edited {
    #[specta(type = specta_typescript::Unknown)]
    pub result: serde_json::Value,
}

/// Where a Guest's Knock stands on their own Mac.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum OpenState {
    /// Finding the GitHub login and ssh key, dialling the owner's Mac and proving the login.
    Proving,
    /// Proved; waits for the owner to compare the Knock words and decide.
    Waiting,
    Accepted,
    Denied,
    Cancelled,
    /// The Knock could not go on; `cause` says why.
    Failed,
}

/// What `share.open` and `share.withdraw` answer: the Guest's Knock through one Share link.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
pub struct OpenKnock {
    pub link: String,
    /// The ssh public key that signed the proof; `None` until one is chosen.
    pub key: Option<String>,
    /// The 4 words both screens show; `None` until the proof is sent.
    pub words: Option<Vec<String>>,
    pub state: OpenState,
    /// Why the Knock is denied, cancelled or failed.
    pub cause: Option<String>,
}

/// What `share.copy` answers: the joined Guest's copy of the shared Workstream, as last pushed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
pub struct ShareCopy {
    /// Each Agent row names the Mac it runs on.
    pub snapshot: ShareSnapshot,
    /// Milliseconds since the Unix epoch, on this Mac's clock, when the owner's last push arrived.
    #[specta(type = specta_typescript::Number)]
    pub at: i64,
    /// Whether the Link to the owner's Mac is up.
    pub up: bool,
}
