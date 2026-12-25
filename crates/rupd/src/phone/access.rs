use std::collections::{HashMap, VecDeque};
use std::net::{IpAddr, Ipv6Addr};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use parking_lot::Mutex;
use sha2::{Digest, Sha256};
use tokio::sync::watch;

use contracts::phone::PhoneOpen;

use super::SignedIn;

pub(crate) const OPEN_FOR: Duration = Duration::from_secs(1800);
const FAILURES: usize = 5;
const FAILURE_WINDOW: Duration = Duration::from_secs(60);
const SEEN_KEPT_EVERY: Duration = Duration::from_secs(10);

pub(crate) struct Clock {
    begun: Instant,
    skew: Mutex<Duration>,
}

impl Clock {
    pub(crate) fn new() -> Self {
        Self {
            begun: Instant::now(),
            skew: Mutex::new(Duration::ZERO),
        }
    }

    pub(crate) fn now(&self) -> Duration {
        self.begun.elapsed() + *self.skew.lock()
    }

    fn wall(&self) -> Duration {
        let since = SystemTime::now().duration_since(UNIX_EPOCH);
        since.unwrap_or_default() + *self.skew.lock()
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn advance(&self, by: Duration) {
        *self.skew.lock() += by;
    }
}

#[derive(Clone)]
pub(crate) struct Ranges(Vec<(IpAddr, u8)>);

impl Ranges {
    pub(crate) fn private() -> Self {
        let v4 = |a, b, prefix| (IpAddr::from([a, b, 0, 0]), prefix);
        Self(vec![
            v4(10, 0, 8),
            v4(172, 16, 12),
            v4(192, 168, 16),
            (IpAddr::V6(Ipv6Addr::new(0xfe80, 0, 0, 0, 0, 0, 0, 0)), 10),
        ])
    }

    #[cfg(test)]
    pub(crate) fn with_loopback(mut self) -> Self {
        self.0.push((IpAddr::from([127, 0, 0, 0]), 8));
        self
    }

    pub(crate) fn admits(&self, ip: IpAddr) -> bool {
        let ip = match ip {
            IpAddr::V6(v6) => v6.to_ipv4_mapped().map_or(ip, IpAddr::V4),
            v4 => v4,
        };
        self.0.iter().any(|&(net, prefix)| within(ip, net, prefix))
    }
}

fn within(ip: IpAddr, net: IpAddr, prefix: u8) -> bool {
    let (ip, net, bits) = match (ip, net) {
        (IpAddr::V4(ip), IpAddr::V4(net)) => {
            (u128::from(u32::from(ip)), u128::from(u32::from(net)), 32)
        }
        (IpAddr::V6(ip), IpAddr::V6(net)) => (u128::from(ip), u128::from(net), 128),
        _ => return false,
    };
    let shift = bits - u32::from(prefix);
    ip >> shift == net >> shift
}

pub(crate) enum SignIn {
    Granted(String),
    Refused,
    TooMany,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Saved {
    key: String,
    id: u32,
    label: String,
    #[serde(default)]
    open: Option<PhoneOpen>,
    #[serde(default)]
    seen: Option<u64>,
}

struct Session {
    phone: SignedIn,
    ended: watch::Sender<()>,
    kept_seen: Duration,
}

#[derive(Default)]
struct State {
    codes: HashMap<String, Duration>,
    sessions: HashMap<String, Session>,
    failures: VecDeque<Duration>,
    download_until: Option<Duration>,
    next: u32,
}

pub(crate) struct Access {
    clock: Clock,
    state: Mutex<State>,
    kept: OnceLock<PathBuf>,
    changed: OnceLock<Arc<dyn Fn() + Send + Sync>>,
}

fn secret() -> String {
    let mut bytes = [0u8; 32];
    if getrandom::fill(&mut bytes).is_err() {
        std::process::abort();
    }
    hex::encode(bytes)
}

fn key(token: &str) -> String {
    hex::encode(Sha256::digest(token.as_bytes()))
}

fn write_whole(file: &Path, saved: &[Saved]) -> std::io::Result<()> {
    let dir = file.parent().unwrap_or(Path::new("."));
    let mut temp = tempfile::NamedTempFile::new_in(dir)?;
    serde_json::to_writer(&mut temp, saved)?;
    temp.persist(file)?;
    Ok(())
}

impl Access {
    pub(crate) fn new(clock: Clock) -> Self {
        Self {
            clock,
            state: Mutex::default(),
            kept: OnceLock::new(),
            changed: OnceLock::new(),
        }
    }

    pub(crate) fn on_change(&self, changed: Arc<dyn Fn() + Send + Sync>) {
        let _ = self.changed.set(changed);
    }

    pub(crate) fn changed(&self) {
        if let Some(changed) = self.changed.get() {
            changed();
        }
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn clock(&self) -> &Clock {
        &self.clock
    }

    pub(crate) fn restore(&self, dir: &Path) {
        let file = dir.join("sessions.json");
        let kept = self.kept.get_or_init(|| file.clone()).clone();
        let saved: Vec<Saved> = std::fs::read(&kept)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        let now = self.clock.wall();
        let mut state = self.state.lock();
        for saved in saved {
            if state.sessions.values().any(|s| s.phone.id == saved.id) {
                continue;
            }
            state.next = state.next.max(saved.id);
            let (ended, _) = watch::channel(());
            let phone = SignedIn {
                id: saved.id,
                label: saved.label,
                open: saved.open,
                last_seen: saved.seen.map_or(now, Duration::from_secs),
            };
            let kept_seen = phone.last_seen;
            state.sessions.insert(
                saved.key,
                Session {
                    phone,
                    ended,
                    kept_seen,
                },
            );
        }
    }

    fn keep(&self, state: &mut State) {
        let Some(file) = self.kept.get() else { return };
        for session in state.sessions.values_mut() {
            session.kept_seen = session.phone.last_seen;
        }
        let saved: Vec<Saved> = state
            .sessions
            .iter()
            .map(|(key, session)| Saved {
                key: key.clone(),
                id: session.phone.id,
                label: session.phone.label.clone(),
                open: session.phone.open.clone(),
                seen: Some(session.phone.last_seen.as_secs()),
            })
            .collect();
        if let Err(err) = write_whole(file, &saved) {
            log::warn!("phone access: sessions not kept: {err}");
        }
    }

    pub(crate) fn issue_code(&self) -> String {
        let code = secret();
        let now = self.clock.now();
        let mut state = self.state.lock();
        state.codes.retain(|_, until| *until > now);
        state.codes.insert(code.clone(), now + OPEN_FOR);
        code
    }

    pub(crate) fn sign_in(&self, code: &str, label: &str) -> SignIn {
        let now = self.clock.now();
        let mut state = self.state.lock();
        state
            .failures
            .retain(|&at| now.saturating_sub(at) < FAILURE_WINDOW);
        if state.failures.len() >= FAILURES {
            return SignIn::TooMany;
        }
        match state.codes.remove(code) {
            Some(until) if until > now => {
                let token = secret();
                state.next += 1;
                let phone = SignedIn {
                    id: state.next,
                    label: label.to_owned(),
                    open: None,
                    last_seen: self.clock.wall(),
                };
                let (ended, _) = watch::channel(());
                let kept_seen = phone.last_seen;
                let session = Session {
                    phone,
                    ended,
                    kept_seen,
                };
                state.sessions.insert(key(&token), session);
                self.keep(&mut state);
                drop(state);
                self.changed();
                SignIn::Granted(token)
            }
            _ => {
                state.failures.push_back(now);
                SignIn::Refused
            }
        }
    }

    pub(crate) fn session(&self, token: &str) -> Option<(u32, watch::Receiver<()>)> {
        let now = self.clock.wall();
        let mut state = self.state.lock();
        let session = state.sessions.get_mut(&key(token))?;
        session.phone.last_seen = now;
        let found = (session.phone.id, session.ended.subscribe());
        if now.saturating_sub(session.kept_seen) >= SEEN_KEPT_EVERY {
            self.keep(&mut state);
        }
        Some(found)
    }

    pub(crate) fn set_open(&self, id: u32, open: Option<PhoneOpen>) {
        let mut state = self.state.lock();
        let session = state.sessions.values_mut().find(|s| s.phone.id == id);
        if let Some(session) = session.filter(|s| s.phone.open != open) {
            session.phone.open = open;
            self.keep(&mut state);
        }
        drop(state);
        self.changed();
    }

    pub(crate) fn phones(&self) -> Vec<SignedIn> {
        let now = self.clock.wall();
        let state = self.state.lock();
        let mut phones: Vec<SignedIn> = state
            .sessions
            .values()
            .map(|session| SignedIn {
                last_seen: now.saturating_sub(session.phone.last_seen),
                ..session.phone.clone()
            })
            .collect();
        phones.sort_by_key(|phone| phone.id);
        phones
    }

    pub(crate) fn sign_out(&self, id: u32) -> bool {
        let mut state = self.state.lock();
        let key = state
            .sessions
            .iter()
            .find(|(_, session)| session.phone.id == id)
            .map(|(key, _)| key.clone());
        let ended = key.is_some_and(|key| state.sessions.remove(&key).is_some());
        self.keep(&mut state);
        drop(state);
        if ended {
            self.changed();
        }
        ended
    }

    pub(crate) fn sign_out_all(&self) {
        let mut state = self.state.lock();
        state.sessions.clear();
        state.codes.clear();
        state.download_until = None;
        self.keep(&mut state);
        drop(state);
        self.changed();
    }

    pub(crate) fn open_download(&self) {
        self.state.lock().download_until = Some(self.clock.now() + OPEN_FOR);
    }

    pub(crate) fn download_open(&self) -> bool {
        let now = self.clock.now();
        self.state
            .lock()
            .download_until
            .is_some_and(|until| until > now)
    }
}
