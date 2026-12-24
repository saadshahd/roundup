#[cfg(any(target_vendor = "apple", test))]
use std::path::Path;
#[cfg(target_vendor = "apple")]
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

const LOOK: Duration = Duration::from_secs(1);

static LOGGED: AtomicBool = AtomicBool::new(false);

#[cfg(any(test, feature = "test-support"))]
pub use stand_in::{StandIn, stand_in};

fn locked() -> bool {
    #[cfg(any(test, feature = "test-support"))]
    if let Some(stand_in) = stand_in::current() {
        return stand_in.look();
    }
    #[cfg(target_vendor = "apple")]
    {
        native::keychain_locked() && !without_keychain()
    }
    #[cfg(not(target_vendor = "apple"))]
    {
        false
    }
}

#[cfg(target_vendor = "apple")]
fn without_keychain() -> bool {
    let config = config_dir(|name| std::env::var(name).ok());
    token_outside_keychain(|name| std::env::var(name).ok(), &config)
}

#[cfg(target_vendor = "apple")]
fn config_dir(env: impl Fn(&str) -> Option<String>) -> PathBuf {
    if let Some(dir) = env("GH_CONFIG_DIR").filter(|dir| !dir.is_empty()) {
        return dir.into();
    }
    if let Some(dir) = env("XDG_CONFIG_HOME").filter(|dir| !dir.is_empty()) {
        return Path::new(&dir).join("gh");
    }
    Path::new(&env("HOME").unwrap_or_default()).join(".config/gh")
}

#[cfg(any(target_vendor = "apple", test))]
pub(crate) fn token_outside_keychain(env: impl Fn(&str) -> Option<String>, config: &Path) -> bool {
    if ["GH_TOKEN", "GITHUB_TOKEN"]
        .iter()
        .any(|name| env(name).is_some_and(|token| !token.is_empty()))
    {
        return true;
    }
    std::fs::read_to_string(config.join("hosts.yml"))
        .ok()
        .and_then(|text| serde_norway::from_str::<serde_norway::Value>(&text).ok())
        .and_then(|hosts| {
            hosts
                .get("github.com")
                .and_then(|host| host.get("oauth_token"))
                .and_then(|token| token.as_str())
                .map(|token| !token.is_empty())
        })
        .unwrap_or(false)
}

pub fn paused() -> bool {
    let paused = locked();
    if paused {
        if !LOGGED.swap(true, Ordering::Relaxed) {
            log::info!("agents: the login keychain is locked, holding the Daemon's gh reads");
        }
    } else {
        LOGGED.store(false, Ordering::Relaxed);
    }
    paused
}

pub async fn wait_while_paused() {
    let mut look = tokio::time::interval_at(tokio::time::Instant::now() + LOOK, LOOK);
    while paused() {
        look.tick().await;
    }
}

#[cfg(any(test, feature = "test-support"))]
mod stand_in {
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};

    pub struct StandIn {
        locked: AtomicBool,
        looks: AtomicUsize,
    }

    impl StandIn {
        pub fn set_locked(&self, locked: bool) {
            self.locked.store(locked, Ordering::Relaxed);
        }

        pub fn looks(&self) -> usize {
            self.looks.load(Ordering::Relaxed)
        }

        pub(super) fn look(&self) -> bool {
            self.looks.fetch_add(1, Ordering::Relaxed);
            self.locked.load(Ordering::Relaxed)
        }
    }

    static CURRENT: Mutex<Option<Arc<StandIn>>> = Mutex::new(None);

    pub fn stand_in(locked: bool) -> Arc<StandIn> {
        let state = Arc::new(StandIn {
            locked: AtomicBool::new(locked),
            looks: AtomicUsize::new(0),
        });
        *CURRENT.lock().unwrap_or_else(|e| e.into_inner()) = Some(Arc::clone(&state));
        state
    }

    pub(super) fn current() -> Option<Arc<StandIn>> {
        CURRENT.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
}

#[cfg(test)]
mod tests;
