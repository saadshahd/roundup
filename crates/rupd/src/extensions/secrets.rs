#[cfg(any(test, not(target_os = "macos")))]
use std::collections::BTreeMap;
use std::sync::Arc;

use contracts::extension::SettingKind;
use serde_json::Value;

#[cfg(any(test, not(target_os = "macos")))]
use parking_lot::Mutex;

pub(crate) trait SecretStore: Send + Sync {
    fn set(&self, account: &str, value: &str) -> Result<(), String>;
    fn has(&self, account: &str) -> bool;
    fn delete(&self, account: &str) -> Result<(), String>;
    fn get(&self, account: &str) -> Option<String>;
}

pub(crate) fn account(extension: &str, setting: &str) -> String {
    format!("{extension}/{setting}")
}

pub(crate) fn kept(kind: SettingKind) -> bool {
    matches!(kind, SettingKind::Secret | SettingKind::Headers)
}

pub(crate) fn headers(store: &dyn SecretStore, account: &str) -> serde_json::Map<String, Value> {
    store
        .get(account)
        .and_then(|kept| serde_json::from_str(&kept).ok())
        .unwrap_or_default()
}

pub(crate) fn system() -> Arc<dyn SecretStore> {
    #[cfg(target_os = "macos")]
    {
        Arc::new(super::keychain::Keychain::default())
    }
    #[cfg(not(target_os = "macos"))]
    {
        Arc::new(Memory::default())
    }
}

#[cfg(any(test, not(target_os = "macos")))]
#[derive(Default)]
pub(crate) struct Memory(Mutex<BTreeMap<String, String>>);

#[cfg(any(test, not(target_os = "macos")))]
impl SecretStore for Memory {
    fn set(&self, account: &str, value: &str) -> Result<(), String> {
        self.0.lock().insert(account.into(), value.into());
        Ok(())
    }
    fn has(&self, account: &str) -> bool {
        self.0.lock().contains_key(account)
    }
    fn delete(&self, account: &str) -> Result<(), String> {
        self.0.lock().remove(account);
        Ok(())
    }
    fn get(&self, account: &str) -> Option<String> {
        self.0.lock().get(account).cloned()
    }
}
