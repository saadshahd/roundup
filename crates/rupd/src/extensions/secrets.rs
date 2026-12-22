#[cfg(any(test, not(target_os = "macos")))]
use std::collections::BTreeMap;
use std::sync::Arc;

use contracts::extension::SettingKind;
use serde_json::Value;

#[cfg(any(test, not(target_os = "macos")))]
use parking_lot::Mutex;

pub(crate) trait SecretStore: Send + Sync {
    fn set(&self, account: &str, value: &str, note: &str) -> Result<(), String>;
    fn note(&self, account: &str) -> Option<String>;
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

pub(crate) fn header_names(store: &dyn SecretStore, account: &str) -> Vec<String> {
    let note = store.note(account).unwrap_or_default();
    note.split(',')
        .filter(|name| !name.is_empty())
        .map(str::to_owned)
        .collect()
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
pub(crate) struct Memory {
    kept: Mutex<BTreeMap<String, (String, String)>>,
    #[cfg(test)]
    pub(super) reads: Mutex<Vec<String>>,
}

#[cfg(any(test, not(target_os = "macos")))]
impl SecretStore for Memory {
    fn set(&self, account: &str, value: &str, note: &str) -> Result<(), String> {
        self.kept
            .lock()
            .insert(account.into(), (value.into(), note.into()));
        Ok(())
    }
    fn note(&self, account: &str) -> Option<String> {
        self.kept.lock().get(account).map(|(_, note)| note.clone())
    }
    fn delete(&self, account: &str) -> Result<(), String> {
        self.kept.lock().remove(account);
        Ok(())
    }
    fn get(&self, account: &str) -> Option<String> {
        #[cfg(test)]
        self.reads.lock().push(account.into());
        self.kept
            .lock()
            .get(account)
            .map(|(value, _)| value.clone())
    }
}
