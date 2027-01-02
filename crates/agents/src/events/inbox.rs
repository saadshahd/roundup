use super::*;

pub type InboxObserver = Arc<dyn Fn(&str, &[u32]) + Send + Sync>;
pub type PromptObserver =
    Arc<dyn Fn(&str, &str) -> std::pin::Pin<Box<dyn Future<Output = ()> + Send>> + Send + Sync>;

type ReadCursor = (PathBuf, Arc<Mutex<u64>>);
pub(crate) type GrownObserver = Arc<dyn Fn(&str, &Path) + Send + Sync>;

#[derive(Default)]
pub(crate) struct InboxState {
    pub(crate) facts: Mutex<HashMap<String, contracts::agent::Inbox>>,
    pub(crate) transcripts: Mutex<HashMap<String, ReadCursor>>,
    pub(super) watches: Mutex<HashMap<String, crate::file_stream::Handle>>,
    pub(crate) observer: std::sync::OnceLock<InboxObserver>,
    pub(crate) prompted: std::sync::OnceLock<PromptObserver>,
    pub(crate) grown: std::sync::OnceLock<GrownObserver>,
}

impl InboxState {
    pub(crate) fn fact(&self, agent: &str) -> Option<contracts::agent::Inbox> {
        let facts = self.facts.lock().unwrap_or_else(|e| e.into_inner());
        facts.get(agent).copied()
    }

    fn set(&self, agent: &str, state: contracts::agent::Inbox) -> bool {
        let mut facts = self.facts.lock().unwrap_or_else(|e| e.into_inner());
        let before = facts.insert(agent.to_owned(), state);
        if state == contracts::agent::Inbox::Mismatch && before != Some(state) {
            log::warn!(
                "agents: Agent {agent}: its Claude Code speaks a messaging protocol this build does not; notes to it stay pending"
            );
        }
        before != Some(state)
    }

    pub(crate) fn forget(&self, agent: &str) {
        let watch = self
            .watches
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(agent);
        drop(watch);
        self.transcripts
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(agent);
        self.facts
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(agent);
    }

    fn cursor(&self, agent: &str) -> Option<Arc<Mutex<u64>>> {
        let files = self.transcripts.lock().unwrap_or_else(|e| e.into_inner());
        files.get(agent).map(|(_, offset)| Arc::clone(offset))
    }

    pub(crate) fn transcript(&self, agent: &str) -> Option<PathBuf> {
        let files = self.transcripts.lock().unwrap_or_else(|e| e.into_inner());
        files.get(agent).map(|(path, _)| path.clone())
    }

    pub(crate) fn read_to(&self, agent: &str) -> u64 {
        self.cursor(agent)
            .map_or(0, |at| *at.lock().unwrap_or_else(|e| e.into_inner()))
    }

    pub(crate) fn rescan(self: &Arc<Self>, agent: &str, from: u64) {
        if let Some(at) = self.cursor(agent) {
            let mut at = at.lock().unwrap_or_else(|e| e.into_inner());
            *at = (*at).min(from);
        }
        self.scan(agent, &serde_json::Value::Null);
    }

    fn watch(self: &Arc<Self>, agent: &str, path: &Path) {
        let watching = self
            .watches
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .contains_key(agent);
        let Ok(file) = path.canonicalize() else {
            return;
        };
        if watching {
            return;
        }
        let (state, name) = (Arc::downgrade(self), agent.to_owned());
        let handle = crate::file_stream::shared().register(
            &file,
            crate::file_stream::Scope::File,
            move |_| {
                if let Some(state) = state.upgrade() {
                    state.scan(&name, &serde_json::Value::Null);
                }
            },
        );
        let mut watches = self.watches.lock().unwrap_or_else(|e| e.into_inner());
        watches.insert(agent.to_owned(), handle);
    }

    pub(crate) fn scan(self: &Arc<Self>, agent: &str, payload: &serde_json::Value) {
        self.scan_using(agent, payload, receipts::recorded);
    }

    pub(super) fn scan_using(
        self: &Arc<Self>,
        agent: &str,
        payload: &serde_json::Value,
        read: impl FnOnce(&Path, u64) -> (Vec<u32>, u64),
    ) {
        let file = {
            let mut files = self.transcripts.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(path) = crate::hooks::see(payload).transcript {
                let same = files.get(agent).is_some_and(|(known, _)| *known == path);
                if !same {
                    self.watches
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .remove(agent);
                    files.insert(agent.to_owned(), (path, Arc::new(Mutex::new(0))));
                }
            }
            files.get(agent).cloned()
        };
        let Some((path, offset)) = file else { return };
        let mut offset = offset.lock().unwrap_or_else(|e| e.into_inner());
        self.watch(agent, &path);
        if let Some(observer) = self.observer.get() {
            let (ids, next) = read(&path, *offset);
            *offset = next;
            if !ids.is_empty() {
                observer(agent, &ids);
            }
        }
        if let Some(grown) = self.grown.get() {
            grown(agent, &path);
        }
    }
}

impl Shared {
    pub(crate) fn keep_inbox(&self, agent: &str, state: contracts::agent::Inbox) {
        if self.events.inbox.set(agent, state) {
            self.rail_view.touch();
            self.publish_if_pending();
        }
    }
}

#[allow(clippy::disallowed_methods)]
#[cfg(test)]
mod tests {
    use std::sync::{Arc, mpsc};
    use std::time::Duration;

    use serde_json::json;

    use crate::store::tests::{owner_agents, running_agent, shared_over_temp_dir};

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn b50_a_write_holds_no_runs_while_a_transcript_is_read() {
        let (dir, _bus, shared) = shared_over_temp_dir(Arc::new(|| 0));
        let id = running_agent(&shared, None);
        let agents = owner_agents(Arc::clone(&shared), dir.path());
        let (entered, reading) = mpsc::channel();
        let (release, released) = mpsc::channel();
        let (state, agent) = (Arc::clone(&shared.events.inbox), id.clone());
        agents.observe_inbox(Arc::new(|_, _| {}));
        let payload = json!({"transcript_path":dir.path().join("a.jsonl")});
        let scan = crate::lane::thread("test", move || {
            state.scan_using(&agent, &payload, |_, at| {
                entered.send(()).unwrap();
                released.recv().unwrap();
                (Vec::new(), at)
            })
        })
        .unwrap();
        reading.recv().unwrap();
        let write = tokio::spawn(async move { agents.inbox_write(&id, &[]).await });
        tokio::time::sleep(Duration::from_millis(500)).await;
        let free = shared.runs.try_lock().is_ok();
        release.send(()).unwrap();
        scan.join().unwrap();
        let _ = write.await;
        assert!(
            free,
            "the write kept the runs locked while it waited for the scan"
        );
    }
}
