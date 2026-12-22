use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::Arc;

use parking_lot::Mutex;
use rpc::RpcError;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::sync::mpsc;

use super::{Host, manifest, record};
use crate::Daemon;

#[derive(Clone, Default, Serialize, Deserialize)]
struct Kept {
    on: bool,
    values: BTreeMap<String, Value>,
}

type ByFolder = BTreeMap<String, Kept>;

pub(super) struct AppWide {
    pub(super) path: Option<PathBuf>,
    memory: Mutex<ByFolder>,
}

impl AppWide {
    pub(super) fn load(path: Option<PathBuf>) -> Self {
        Self {
            path,
            memory: Mutex::default(),
        }
    }

    fn get(&self, dir: &str) -> Kept {
        let of = |all: &ByFolder| all.get(dir).cloned().unwrap_or_default();
        match &self.path {
            Some(path) => of(&record::read(path)),
            None => of(&self.memory.lock()),
        }
    }

    fn change(&self, change: impl FnOnce(&mut ByFolder)) -> Result<(), RpcError> {
        let apply = |all: &mut ByFolder| {
            change(all);
            true
        };
        match &self.path {
            Some(path) => record::update(path, apply).map_err(RpcError::internal),
            None => {
                apply(&mut self.memory.lock());
                Ok(())
            }
        }
    }
}

impl Host {
    pub(super) fn watch_app_wide(
        &self,
        daemon: &Arc<Daemon>,
        changes: mpsc::UnboundedSender<BTreeSet<String>>,
    ) -> Option<agents::file_stream::Handle> {
        let weak = Arc::downgrade(daemon);
        let path = self.app.path.as_ref()?;
        Some(agents::file_stream::shared().register(
            path,
            agents::file_stream::Scope::File,
            move |_| {
                if let Some(daemon) = weak.upgrade() {
                    let _ = changes.send(daemon.extensions.turned_elsewhere(&daemon));
                    daemon.extensions.publish(&daemon);
                }
            },
        ))
    }

    fn is_app_wide(&self, dir: &str) -> bool {
        self.bundled
            .iter()
            .chain([&self.dir])
            .find_map(|root| manifest::read(&root.join(dir)).ok())
            .is_some_and(|(_, manifest)| manifest.app_wide)
    }

    pub(crate) fn state_of(
        &self,
        daemon: &Daemon,
        dir: &str,
    ) -> Result<(bool, BTreeMap<String, Value>), RpcError> {
        if self.is_app_wide(dir) {
            let kept = self.app.get(dir);
            return Ok((kept.on, kept.values));
        }
        daemon.agents.extension_state(dir)
    }

    pub(crate) fn keep_on(&self, daemon: &Daemon, dir: &str, on: bool) -> Result<(), RpcError> {
        if self.is_app_wide(dir) {
            return self
                .app
                .change(|all| all.entry(dir.into()).or_default().on = on);
        }
        daemon.agents.set_extension_on(dir, on)
    }

    pub(super) fn keep_setting(
        &self,
        daemon: &Daemon,
        dir: &str,
        name: &str,
        value: &Value,
    ) -> Result<(), RpcError> {
        if self.is_app_wide(dir) {
            return self.app.change(|all| {
                let values = &mut all.entry(dir.into()).or_default().values;
                values.insert(name.into(), value.clone());
            });
        }
        daemon.agents.set_extension_setting(dir, name, value)
    }

    pub(super) fn drop_state(&self, daemon: &Daemon, dir: &str) -> Result<(), RpcError> {
        self.app.change(|all| drop(all.remove(dir)))?;
        daemon.agents.set_extension_on(dir, false)
    }

    pub(super) fn turned_elsewhere(&self, daemon: &Daemon) -> BTreeSet<String> {
        let known: Vec<(String, bool)> = self
            .state
            .lock()
            .loaded
            .iter()
            .filter(|(_, loaded)| !loaded.settings.is_empty())
            .map(|(dir, loaded)| (dir.clone(), loaded.off))
            .collect();
        let turned: BTreeSet<String> = known
            .into_iter()
            .filter(|(dir, off)| self.is_app_wide(dir) && *off == Self::is_on(daemon, dir))
            .map(|(dir, _)| dir)
            .collect();
        let mut state = self.state.lock();
        for dir in &turned {
            if let Some(loaded) = state.loaded.get_mut(dir) {
                loaded.fingerprint.clear();
            }
        }
        turned
    }
}
