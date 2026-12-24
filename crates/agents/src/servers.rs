use contracts::links::{LiveServer, ServersEvent};
use contracts::{Actor, EventData};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeSet, HashMap, HashSet},
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
};

use crate::claude_code::servers::{Named, addresses, assistant_text};
use crate::{Agents, Shared};

const MAX_NAMED: usize = 32;

#[derive(Default)]
pub(crate) struct Servers {
    named: Mutex<HashMap<String, Vec<Named>>>,
    read: Mutex<HashMap<String, (PathBuf, u64)>>,
    shown: Mutex<HashMap<String, Vec<LiveServer>>>,
    woken: OnceLock<Box<dyn Fn() + Send + Sync>>,
}

#[derive(Serialize, Deserialize)]
struct Cursor {
    path: PathBuf,
    offset: u64,
}

fn agent_file(dir: &Path, id: &str, kind: &str) -> Option<PathBuf> {
    id.bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        .then(|| dir.join("agents").join(format!("{id}.{kind}.json")))
}

fn load<T: serde::de::DeserializeOwned>(dir: &Path, id: &str, kind: &str) -> Option<T> {
    serde_json::from_slice(&std::fs::read(agent_file(dir, id, kind)?).ok()?).ok()
}

fn save<T: Serialize>(dir: &Path, id: &str, kind: &str, value: &T) {
    if let (Some(file), Ok(value)) = (agent_file(dir, id, kind), serde_json::to_value(value)) {
        let _ = crate::launch_files::replace_file(&file, &value);
    }
}

impl Servers {
    pub(crate) fn forget(&self, dir: &Path, id: &str) {
        self.named
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(id);
        self.read
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(id);
        self.shown
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(id);
        for kind in ["read", "named"] {
            if let Some(file) = agent_file(dir, id, kind) {
                let _ = std::fs::remove_file(file);
            }
        }
    }

    pub(crate) fn shown(&self, id: &str) -> Vec<LiveServer> {
        self.shown
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(id)
            .cloned()
            .unwrap_or_default()
    }

    pub(crate) fn ports(
        &self,
        dir: &Path,
        live: &HashSet<String>,
    ) -> HashMap<String, HashSet<u16>> {
        let mut named = self.named.lock().unwrap_or_else(|e| e.into_inner());
        live.iter()
            .filter_map(|id| {
                let list = named
                    .entry(id.clone())
                    .or_insert_with(|| load(dir, id, "named").unwrap_or_default());
                (!list.is_empty()).then(|| (id.clone(), list.iter().map(|n| n.port).collect()))
            })
            .collect()
    }

    fn listed(&self, id: &str, ports: &BTreeSet<u16>) -> Vec<LiveServer> {
        self.named
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(id)
            .into_iter()
            .flatten()
            .filter(|n| ports.contains(&n.port))
            .map(|n| LiveServer {
                url: n.url.clone(),
                name: n.name.clone(),
            })
            .collect()
    }

    fn serving(&self, id: &str, listening: &BTreeSet<u16>) -> Option<Vec<LiveServer>> {
        let list = self.listed(id, listening);
        self.show(id, list.clone()).then_some(list)
    }

    fn show(&self, id: &str, list: Vec<LiveServer>) -> bool {
        let mut shown = self.shown.lock().unwrap_or_else(|e| e.into_inner());
        if shown.get(id).map_or(list.is_empty(), |old| *old == list) {
            return false;
        }
        shown.insert(id.to_owned(), list);
        true
    }

    fn name(&self, dir: &Path, id: &str, found: Vec<Named>) {
        let mut named = self.named.lock().unwrap_or_else(|e| e.into_inner());
        let list = named
            .entry(id.to_owned())
            .or_insert_with(|| load(dir, id, "named").unwrap_or_default());
        let before = list.clone();
        for address in found {
            list.retain(|old| old.port != address.port);
            list.push(address);
        }
        list.drain(..list.len().saturating_sub(MAX_NAMED));
        if *list == before {
            return;
        }
        save(dir, id, "named", list);
        drop(named);
        if let Some(wake) = self.woken.get() {
            wake();
        }
    }

    fn assistant_text(&self, dir: &Path, id: &str, path: PathBuf) -> String {
        let mut read = self.read.lock().unwrap_or_else(|e| e.into_inner());
        let known = match read.get(id) {
            Some(known) => Some(known.clone()),
            None => load::<Cursor>(dir, id, "read").map(|c| (c.path, c.offset)),
        };
        let from = known
            .filter(|(known, _)| *known == path)
            .map_or(0, |(_, offset)| offset);
        let (text, next) = assistant_text(&path, from);
        if next != from {
            save(
                dir,
                id,
                "read",
                &Cursor {
                    path: path.clone(),
                    offset: next,
                },
            );
        }
        read.insert(id.to_owned(), (path, next));
        text
    }
}

impl Shared {
    pub(super) fn read_servers(&self, id: &str, payload: &serde_json::Value) {
        let seen = crate::hooks::see(payload);
        let (Some(path), "Stop") = (seen.transcript, seen.name) else {
            return;
        };
        let Some(shared) = self.me.upgrade() else {
            return;
        };
        let id = id.to_owned();
        tokio::spawn(async move {
            let _ = crate::lane::unlaned()
                .joined(move || {
                    let dir = &shared.rail_view.data_dir;
                    let text = shared.events.servers.assistant_text(dir, &id, path);
                    shared.events.servers.name(dir, &id, addresses(&text));
                })
                .await;
        });
    }
}

impl Agents {
    pub fn on_server_named(&self, wake: impl Fn() + Send + Sync + 'static) {
        let _ = self.shared.events.servers.woken.set(Box::new(wake));
    }

    pub fn named_ports(&self) -> HashMap<String, HashSet<u16>> {
        self.shared
            .events
            .servers
            .ports(&self.shared.rail_view.data_dir, &self.live_agents())
    }

    pub fn serving(&self, id: &str, listening: &BTreeSet<u16>) {
        if let Some(list) = self.shared.events.servers.serving(id, listening) {
            self.shared.bus.emit(
                Actor::daemon(),
                EventData::AgentServers(Box::new(ServersEvent {
                    id: id.to_owned(),
                    servers: list,
                })),
            );
        }
    }
}

#[cfg(test)]
#[path = "servers_tests.rs"]
mod tests;
