//! SH5 to SH9: the knock. A Share link takes a Knock, hands back a one-time nonce bound to the
//! caller's peer nodekey, and `prove` admits the login only when a key GitHub lists for it signed
//! the message that names every party. The owner's own App accepts a proven Knock by an attested click.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use self::sshsig::{Ed25519Key, Sshsig};
use contracts::share::{Knock, KnockChallenge, KnockState, ProveParams, ShareLink};
use parking_lot::Mutex;

use crate::Conn;
use crate::route::{policy::Gate, require_attested};

pub mod guest;
mod push;
pub mod sshsig;
pub mod tailcat;
pub mod words;

#[cfg(test)]
mod tests;

pub const NAMESPACE: &str = "roundup-knock@1";
pub const LINK_DAYS_MS: i64 = 7 * 24 * 60 * 60 * 1000;
pub const NONCE_MS: i64 = 5 * 60 * 1000;
pub const QUEUE_MAX: usize = 20;

/// Why the owner's Mac refused a call.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ShareError {
    #[error("the Share link is closed")]
    LinkClosed,
    #[error("{QUEUE_MAX} knocks are waiting")]
    QueueFull,
    #[error("no such knock")]
    NoKnock,
    #[error("the knock is not waiting for a proof")]
    NotProving,
    #[error("the nonce expired")]
    NonceExpired,
    #[error("the connection's nodekey is not the knock's")]
    OtherNodekey,
    #[error("the signature does not prove this knock")]
    BadSignature,
    #[error("GitHub does not list {key} for {login}")]
    KeyNotListed { login: String, key: String },
    #[error("GitHub is unreachable: {0}")]
    GithubUnreachable(String),
    #[error("not a GitHub login")]
    BadLogin,
    #[error("the knock is not proven")]
    NotProven,
    #[error("no such Guest")]
    NoGuest,
    #[error("not attested")]
    NotAttested,
    #[error("{0}")]
    Tailcat(#[from] tailcat::TailcatError),
    #[error("the system random source failed")]
    RandomSource,
}

/// The keys GitHub lists for a login, as `ssh-<algorithm> <base64>` lines: the owner's own `gh api users/<login>/keys`.
pub trait GithubKeys: Send + Sync {
    fn keys(&self, login: &str) -> Result<Vec<String>, String>;

    fn login(&self) -> Result<String, String> {
        Err("no login".to_owned())
    }
}

/// The owner's `gh`, through the Daemon's own environment.
pub struct Gh;

impl GithubKeys for Gh {
    fn login(&self) -> Result<String, String> {
        let out =
            rpc::busy::output(rpc::busy::command("gh").args(["api", "user", "--jq", ".login"]))
                .map_err(|e| e.to_string())?;
        if !out.status.success() {
            let err = String::from_utf8_lossy(&out.stderr);
            return Err(err.lines().next().unwrap_or("gh failed").to_owned());
        }
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_owned())
    }

    fn keys(&self, login: &str) -> Result<Vec<String>, String> {
        let out = rpc::busy::output(rpc::busy::command("gh").args([
            "api",
            &format!("users/{login}/keys"),
            "--jq",
            ".[].key",
        ]))
        .map_err(|e| e.to_string())?;
        if !out.status.success() {
            let err = String::from_utf8_lossy(&out.stderr);
            return Err(err.lines().next().unwrap_or("gh failed").to_owned());
        }
        Ok(String::from_utf8_lossy(&out.stdout)
            .lines()
            .map(str::to_owned)
            .collect())
    }
}

/// EP1's proof in hand: only a connection that sent the start's secret holds one.
pub struct Attestation(());

impl Attestation {
    pub fn of(conn: &Conn) -> Result<Self, ShareError> {
        require_attested(Gate::Attested, conn).map_err(|_| ShareError::NotAttested)?;
        Ok(Self(()))
    }
}

/// A person the owner accepted: the login, the key GitHub listed and the Tailcat key of their Mac.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Guest {
    pub login: String,
    pub fingerprint: String,
    pub nodekey: String,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Link {
    workstream: String,
    id: String,
    made_at: i64,
    revoked: bool,
}

struct Pending {
    knock: Knock,
    link: String,
    nodekey: String,
    nonce: String,
    issued_at: i64,
    message: Option<Vec<u8>>,
    fingerprint: Option<String>,
}

#[derive(Default)]
struct State {
    links: Vec<Link>,
    knocks: Vec<Pending>,
    guests: HashMap<String, Vec<Guest>>,
}

pub struct Share {
    owner_key: String,
    clock: Arc<dyn Fn() -> i64 + Send + Sync>,
    github: Arc<dyn GithubKeys>,
    tailcat: Option<Arc<tailcat::Tailcat>>,
    store: Option<PathBuf>,
    relay: Mutex<String>,
    login: Mutex<Option<String>>,
    random: fn(&mut [u8]) -> Result<(), getrandom::Error>,
    state: Mutex<State>,
}

impl Share {
    pub fn owner_key(&self) -> &str {
        &self.owner_key
    }

    pub fn owner_login(&self) -> String {
        if let Some(login) = self.login.lock().clone() {
            return login;
        }
        match self.github.login() {
            Ok(login) if !login.is_empty() => {
                *self.login.lock() = Some(login.clone());
                login
            }
            _ => String::new(),
        }
    }

    fn random_hex(&self, bytes: usize) -> Result<String, ShareError> {
        let mut buf = vec![0u8; bytes];
        (self.random)(&mut buf).map_err(|_| ShareError::RandomSource)?;
        Ok(hex::encode(buf))
    }
}

impl Share {
    pub fn new(
        owner_key: String,
        clock: Arc<dyn Fn() -> i64 + Send + Sync>,
        github: Arc<dyn GithubKeys>,
    ) -> Self {
        Self {
            owner_key,
            clock,
            github,
            tailcat: None,
            store: None,
            relay: Mutex::default(),
            login: Mutex::default(),
            random: getrandom::fill,
            state: Mutex::default(),
        }
    }

    /// Serve each shared Workstream through one Tailcat child; its full address heads the link.
    #[must_use]
    pub fn with_tailcat(mut self, tailcat: Arc<tailcat::Tailcat>) -> Self {
        self.tailcat = Some(tailcat);
        self
    }

    #[must_use]
    pub fn with_store(mut self, path: PathBuf) -> Self {
        let links = std::fs::read(&path)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        self.state.get_mut().links = links;
        self.store = Some(path);
        self
    }

    fn save(&self, state: &State) {
        let Some(path) = &self.store else { return };
        let Ok(bytes) = serde_json::to_vec(&state.links) else {
            return;
        };
        let tmp = path.with_extension("tmp");
        if std::fs::write(&tmp, bytes).is_ok() {
            let _ = std::fs::rename(&tmp, path);
        }
    }

    pub fn resume(&self) -> Vec<(String, ShareError)> {
        let Some(tailcat) = &self.tailcat else {
            return Vec::new();
        };
        let relay = self.relay.lock().clone();
        let live: Vec<String> = self
            .state
            .lock()
            .links
            .iter()
            .filter(|l| self.live(l))
            .map(|l| l.workstream.clone())
            .collect();
        live.into_iter()
            .filter_map(|ws| tailcat.resume(&ws, &relay).err().map(|e| (ws, e.into())))
            .collect()
    }

    /// The relay URL of Settings → Sharing; empty means Tailscale's free relays. A Workstream already shared keeps its key's relay.
    pub fn set_relay(&self, relay: &str) {
        relay.clone_into(&mut self.relay.lock());
    }

    fn live(&self, link: &Link) -> bool {
        !link.revoked && (self.clock)() < link.made_at + LINK_DAYS_MS
    }

    /// `share.start`: the live Share link of `workstream`, made when it has none.
    pub fn start(&self, workstream: &str) -> Result<ShareLink, ShareError> {
        let base = match &self.tailcat {
            Some(tailcat) => {
                let relay = self.relay.lock().clone();
                tailcat.start(workstream, &relay)?
            }
            None => self.owner_key.clone(),
        };
        let mut state = self.state.lock();
        if !state
            .links
            .iter()
            .any(|l| l.workstream == workstream && self.live(l))
        {
            let id = self.random_hex(16)?;
            state.links.retain(|l| l.workstream != workstream);
            state.links.push(Link {
                workstream: workstream.to_owned(),
                id,
                made_at: (self.clock)(),
                revoked: false,
            });
            self.save(&state);
        }
        let link = state
            .links
            .iter()
            .find(|l| l.workstream == workstream)
            .map(|l| (l.id.clone(), l.made_at))
            .unwrap_or_default();
        Ok(ShareLink {
            workstream: workstream.to_owned(),
            address: format!("{base}/{}", link.0),
            expires_at: link.1 + LINK_DAYS_MS,
            revoked: false,
        })
    }

    /// `share.revoke`: the link takes no new knock; accepted Guests stay.
    pub fn revoke(&self, workstream: &str) {
        let mut state = self.state.lock();
        for link in &mut state.links {
            if link.workstream == workstream {
                link.revoked = true;
            }
        }
        self.save(&state);
    }

    /// `share.stop`: the link is gone; accepted Guests stay.
    pub fn stop(&self, workstream: &str) {
        if let Some(tailcat) = &self.tailcat {
            tailcat.stop(workstream);
        }
        let mut state = self.state.lock();
        state.links.retain(|l| l.workstream != workstream);
        self.save(&state);
    }

    /// `share.knock`: queue a Knock and hand back its nonce, bound to the connection's `peer` nodekey.
    pub fn knock(
        &self,
        link: &str,
        peer: &str,
        claimed: &str,
    ) -> Result<KnockChallenge, ShareError> {
        if peer != claimed {
            return Err(ShareError::OtherNodekey);
        }
        let mut state = self.state.lock();
        let found = state
            .links
            .iter()
            .find(|l| l.id == link && self.live(l))
            .ok_or(ShareError::LinkClosed)?;
        let workstream = found.workstream.clone();
        let named = workstream.clone();
        let open = state
            .knocks
            .iter()
            .filter(|k| k.knock.workstream == workstream && is_open(k.knock.state))
            .count();
        if open >= QUEUE_MAX {
            return Err(ShareError::QueueFull);
        }
        let now = (self.clock)();
        let id = self.random_hex(8)?;
        let nonce = self.random_hex(32)?;
        state.knocks.push(Pending {
            knock: Knock {
                id: id.clone(),
                workstream,
                login: None,
                words: None,
                fingerprint: None,
                state: KnockState::Proving,
                at: now,
            },
            link: link.to_owned(),
            nodekey: peer.to_owned(),
            nonce: nonce.clone(),
            issued_at: now,
            message: None,
            fingerprint: None,
        });
        Ok(KnockChallenge {
            knock: id,
            nonce,
            workstream: named,
            owner_key: self.owner_key.clone(),
        })
    }

    /// The bytes a Guest signs: every party and the nonce, in one fixed order.
    pub fn signed_message(
        &self,
        workstream: &str,
        link: &str,
        guest_key: &str,
        login: &str,
        nonce: &str,
    ) -> Vec<u8> {
        message(workstream, link, &self.owner_key, guest_key, login, nonce)
    }

    /// `share.prove` on the connection whose peer nodekey is `peer`.
    pub fn prove(&self, peer: &str, params: &ProveParams) -> Result<Knock, ShareError> {
        let login = params.login.to_ascii_lowercase();
        if login.is_empty() || !login.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
            return Err(ShareError::BadLogin);
        }
        let (message, key) = {
            let state = self.state.lock();
            let pending = state
                .knocks
                .iter()
                .find(|k| k.knock.id == params.knock)
                .ok_or(ShareError::NoKnock)?;
            if pending.knock.state != KnockState::Proving {
                return Err(ShareError::NotProving);
            }
            if (self.clock)() - pending.issued_at >= NONCE_MS {
                return Err(ShareError::NonceExpired);
            }
            if pending.nodekey != peer {
                return Err(ShareError::OtherNodekey);
            }
            let message = message(
                &pending.knock.workstream,
                &pending.link,
                &self.owner_key,
                &pending.nodekey,
                &login,
                &pending.nonce,
            );
            let sig = Sshsig::from_pem(&params.signature).ok_or(ShareError::BadSignature)?;
            if !sig.verify(NAMESPACE, &message) {
                return Err(ShareError::BadSignature);
            }
            (message, sig.key)
        };
        let fingerprint = key.fingerprint();
        let listed = self
            .github
            .keys(&login)
            .map_err(ShareError::GithubUnreachable)?;
        let is_listed = listed
            .iter()
            .filter_map(|line| Ed25519Key::from_openssh(line))
            .any(|k| k == key);
        if !is_listed {
            return Err(ShareError::KeyNotListed {
                login,
                key: fingerprint,
            });
        }
        let mut state = self.state.lock();
        let pending = state
            .knocks
            .iter_mut()
            .find(|k| k.knock.id == params.knock)
            .ok_or(ShareError::NoKnock)?;
        if pending.knock.state != KnockState::Proving {
            return Err(ShareError::NotProving);
        }
        pending.knock.login = Some(login);
        pending.knock.words = Some(words::of(&message));
        pending.knock.fingerprint = Some(fingerprint.clone());
        pending.knock.state = KnockState::Waiting;
        pending.message = Some(message);
        pending.fingerprint = Some(fingerprint);
        Ok(pending.knock.clone())
    }

    /// `share.knocks`: the Knocks of one shared Workstream.
    pub fn knocks(&self, workstream: &str) -> Vec<Knock> {
        self.state
            .lock()
            .knocks
            .iter()
            .filter(|k| k.knock.workstream == workstream)
            .map(|k| k.knock.clone())
            .collect()
    }

    /// `share.accept`: the owner's attested click on a proven Knock of a live link.
    pub fn accept(&self, _attested: &Attestation, knock: &str) -> Result<Guest, ShareError> {
        let mut state = self.state.lock();
        let at = state
            .knocks
            .iter()
            .position(|k| k.knock.id == knock)
            .ok_or(ShareError::NoKnock)?;
        let pending = state.knocks.get(at).ok_or(ShareError::NoKnock)?;
        if pending.knock.state != KnockState::Waiting {
            return Err(ShareError::NotProven);
        }
        let open = state
            .links
            .iter()
            .any(|l| l.id == pending.link && self.live(l));
        if !open {
            return Err(ShareError::LinkClosed);
        }
        let guest = Guest {
            login: pending.knock.login.clone().unwrap_or_default(),
            fingerprint: pending.fingerprint.clone().unwrap_or_default(),
            nodekey: pending.nodekey.clone(),
        };
        let workstream = pending.knock.workstream.clone();
        if let Some(pending) = state.knocks.get_mut(at) {
            pending.knock.state = KnockState::Accepted;
        }
        state
            .guests
            .entry(workstream)
            .or_default()
            .push(guest.clone());
        Ok(guest)
    }

    /// The Workstream `knock` asked to join.
    pub fn workstream_of(&self, knock: &str) -> Option<String> {
        let state = self.state.lock();
        let pending = state.knocks.iter().find(|k| k.knock.id == knock)?;
        Some(pending.knock.workstream.clone())
    }

    /// `share.deny`: the owner's attested refusal of an open Knock; the person stays out.
    pub fn deny(&self, _attested: &Attestation, knock: &str) -> Result<(), ShareError> {
        let mut state = self.state.lock();
        let pending = state
            .knocks
            .iter_mut()
            .find(|k| k.knock.id == knock)
            .ok_or(ShareError::NoKnock)?;
        if !is_open(pending.knock.state) {
            return Err(ShareError::NoKnock);
        }
        pending.knock.state = KnockState::Denied;
        Ok(())
    }

    /// `share.remove`: the Guest `login` leaves `workstream`'s roster; returns the Guest cut off.
    pub fn remove(
        &self,
        _attested: &Attestation,
        workstream: &str,
        login: &str,
    ) -> Result<Guest, ShareError> {
        let mut state = self.state.lock();
        let guests = state
            .guests
            .get_mut(workstream)
            .ok_or(ShareError::NoGuest)?;
        let at = guests
            .iter()
            .position(|g| g.login.eq_ignore_ascii_case(login))
            .ok_or(ShareError::NoGuest)?;
        Ok(guests.remove(at))
    }

    /// The login of the first `waiting` Knock of each Workstream whose link still stands.
    pub fn waiting(&self) -> std::collections::BTreeMap<String, String> {
        let state = self.state.lock();
        let mut out = std::collections::BTreeMap::new();
        for pending in &state.knocks {
            let Some(login) = pending
                .knock
                .login
                .as_ref()
                .filter(|_| pending.knock.state == KnockState::Waiting)
            else {
                continue;
            };
            if state.links.iter().any(|l| l.id == pending.link) {
                out.entry(pending.knock.workstream.clone())
                    .or_insert_with(|| login.clone());
            }
        }
        out
    }

    /// The Guests accepted into `workstream`.
    pub fn guests(&self, workstream: &str) -> Vec<Guest> {
        self.state
            .lock()
            .guests
            .get(workstream)
            .cloned()
            .unwrap_or_default()
    }
}

fn is_open(state: KnockState) -> bool {
    matches!(state, KnockState::Proving | KnockState::Waiting)
}

pub(crate) fn message(
    workstream: &str,
    link: &str,
    owner_key: &str,
    guest_key: &str,
    login: &str,
    nonce: &str,
) -> Vec<u8> {
    format!(
        "{NAMESPACE}\nworkstream={workstream}\nlink={link}\nowner={owner_key}\nguest={guest_key}\nlogin={login}\nnonce={nonce}\n"
    )
    .into_bytes()
}
