use contracts::servers::{Server, ServerList, ServersEvent};
use contracts::{Actor, EventData};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, OnceLock},
};

use crate::{Agents, Shared, claude_code};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Named {
    port: u16,
    url: String,
    name: Option<String>,
}

#[derive(Clone, Default, Serialize, Deserialize)]
struct Saved {
    path: PathBuf,
    offset: u64,
    named: Vec<Named>,
}

#[derive(Default)]
pub(crate) struct Servers {
    saved: Mutex<HashMap<String, Saved>>,
    listening: Mutex<HashMap<String, HashSet<u16>>>,
    shown: Mutex<HashMap<String, ServerList>>,
    loaded: OnceLock<()>,
}

fn file(dir: &Path, id: &str) -> Option<PathBuf> {
    id.bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        .then(|| dir.join("agents").join(format!("{id}.servers.json")))
}

fn load(dir: &Path, id: &str) -> Option<Saved> {
    serde_json::from_slice(&std::fs::read(file(dir, id)?).ok()?).ok()
}

fn save(dir: &Path, id: &str, saved: &Saved) {
    let (Some(file), Ok(value)) = (file(dir, id), serde_json::to_value(saved)) else {
        return;
    };
    let _ = crate::launch_files::replace_file(&file, &value);
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

impl Servers {
    pub(crate) fn get(&self, id: &str) -> ServerList {
        lock(&self.shown).get(id).cloned().unwrap_or_default()
    }

    pub(crate) fn forget(&self, id: &str, dir: &Path) {
        lock(&self.saved).remove(id);
        lock(&self.listening).remove(id);
        lock(&self.shown).remove(id);
        if let Some(file) = file(dir, id) {
            let _ = std::fs::remove_file(file);
        }
    }

    fn load_all(&self, dir: &Path) {
        self.loaded.get_or_init(|| {
            let Ok(entries) = std::fs::read_dir(dir.join("agents")) else {
                return;
            };
            let mut saved = lock(&self.saved);
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().into_owned();
                if let Some(id) = name.strip_suffix(".servers.json")
                    && let Some(each) = load(dir, id)
                    && !each.named.is_empty()
                {
                    saved.entry(id.to_owned()).or_insert(each);
                }
            }
        });
    }

    pub(crate) fn wanted(&self, dir: &Path) -> HashMap<String, HashSet<u16>> {
        self.load_all(dir);
        lock(&self.saved)
            .iter()
            .filter(|(_, saved)| !saved.named.is_empty())
            .map(|(id, saved)| (id.clone(), saved.named.iter().map(|n| n.port).collect()))
            .collect()
    }

    fn read_turn(&self, dir: &Path, id: &str, path: PathBuf) -> bool {
        self.load_all(dir);
        let mut saved = lock(&self.saved);
        let known = match saved.get(id) {
            Some(known) => known.clone(),
            None => load(dir, id).unwrap_or_default(),
        };
        let from = if known.path == path { known.offset } else { 0 };
        let (text, next) = claude_code::servers::assistant_text(&path, from);
        let mut now = Saved {
            path,
            offset: next,
            named: known.named.clone(),
        };
        for address in claude_code::servers::addresses(&text) {
            now.named.retain(|each| each.port != address.port);
            now.named.push(Named {
                port: address.port,
                url: address.url,
                name: address.name,
            });
        }
        let changed = now.named != known.named;
        if next != from || changed {
            save(dir, id, &now);
        }
        saved.insert(id.to_owned(), now);
        changed
    }

    fn list(&self, id: &str) -> ServerList {
        let listening = lock(&self.listening);
        let open = listening.get(id);
        ServerList {
            servers: lock(&self.saved)
                .get(id)
                .into_iter()
                .flat_map(|saved| &saved.named)
                .filter(|named| open.is_some_and(|open| open.contains(&named.port)))
                .map(|named| Server {
                    url: named.url.clone(),
                    name: named.name.clone(),
                })
                .collect(),
        }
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
            let reader = Arc::clone(&shared);
            let name = id.clone();
            let Ok(changed) = crate::lane::unlaned()
                .joined(move || {
                    let dir = reader.rail_view.data_dir.clone();
                    reader.events.servers.read_turn(&dir, &name, path)
                })
                .await
            else {
                return;
            };
            if changed {
                shared.publish_servers(&id);
            }
        });
    }

    pub(crate) fn publish_servers(&self, id: &str) {
        let list = self.events.servers.list(id);
        let mut shown = lock(&self.events.servers.shown);
        let before = shown
            .get(id)
            .map_or(true, |before| before.servers.is_empty());
        if list.servers.is_empty() && before {
            shown.remove(id);
            return;
        }
        if shown.get(id) == Some(&list) {
            return;
        }
        shown.insert(id.to_owned(), list.clone());
        drop(shown);
        self.bus.emit(
            Actor::daemon(),
            EventData::AgentServers(Box::new(ServersEvent {
                id: id.to_owned(),
                list,
            })),
        );
    }
}

impl Agents {
    pub fn named_ports(&self) -> HashMap<String, HashSet<u16>> {
        let shared = &self.shared;
        shared.events.servers.wanted(&shared.rail_view.data_dir)
    }

    pub fn report_listening(&self, now: HashMap<String, HashSet<u16>>) {
        let shared = &self.shared;
        let before = std::mem::replace(&mut *lock(&shared.events.servers.listening), now.clone());
        let ids: HashSet<&String> = before.keys().chain(now.keys()).collect();
        for id in ids {
            if before.get(id) != now.get(id) {
                shared.publish_servers(id);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(text: &str) -> String {
        format!(
            "{{\"type\":\"assistant\",\"message\":{{\"content\":[{{\"type\":\"text\",\"text\":\"{text}\"}}]}}}}\n"
        )
    }

    #[test]
    fn lks3_a_restart_keeps_the_named_addresses_and_reads_only_after_the_stored_offset() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("agents")).unwrap();
        let path = dir.path().join("record.jsonl");
        std::fs::write(&path, line("[Draft](http://localhost:5312/a)")).unwrap();
        let first = Servers::default();
        assert!(first.read_turn(dir.path(), "00000001-aaaa", path.clone()));

        let mut grown = std::fs::read(&path).unwrap();
        grown.extend(line("and http://localhost:3000").bytes());
        std::fs::write(&path, grown).unwrap();
        let restarted = Servers::default();
        assert!(restarted.read_turn(dir.path(), "00000001-aaaa", path.clone()));
        assert!(!restarted.read_turn(dir.path(), "00000001-aaaa", path));
        let wanted = restarted.wanted(dir.path());
        assert_eq!(wanted["00000001-aaaa"], HashSet::from([5312, 3000]));
    }

    #[test]
    fn lks6_a_server_shows_only_while_its_named_port_is_listening_and_agents_naming_nothing_are_not_read()
     {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("agents")).unwrap();
        let path = dir.path().join("record.jsonl");
        std::fs::write(
            &path,
            line("[Draft](http://localhost:5312/a) and http://127.0.0.1:3000"),
        )
        .unwrap();
        let servers = Servers::default();
        servers.read_turn(dir.path(), "00000001-aaaa", path);
        assert!(!servers.wanted(dir.path()).contains_key("00000002-bbbb"));

        let urls = |servers: &Servers| -> Vec<(String, Option<String>)> {
            servers
                .list("00000001-aaaa")
                .servers
                .into_iter()
                .map(|s| (s.url, s.name))
                .collect()
        };
        assert!(urls(&servers).is_empty());
        lock(&servers.listening).insert("00000001-aaaa".into(), HashSet::from([5312, 9999]));
        assert_eq!(
            urls(&servers),
            vec![(
                "http://localhost:5312/a".to_owned(),
                Some("Draft".to_owned())
            )]
        );
        lock(&servers.listening).insert("00000001-aaaa".into(), HashSet::new());
        assert!(urls(&servers).is_empty());
    }
}
