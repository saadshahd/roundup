use super::*;

/// B50, B51: told the Message ids an Agent's transcript records as received from another session.
pub type InboxObserver = Arc<dyn Fn(&str, &[u32]) + Send + Sync>;

type ReadCursor = (PathBuf, Arc<Mutex<u64>>);
/// Told an Agent's id and its transcript path.
pub(crate) type GrownObserver = Arc<dyn Fn(&str, &Path) + Send + Sync>;

#[derive(Default)]
pub(crate) struct InboxState {
    /// B51: the latest check of each Agent's inbox, the Rail fact `inbox`.
    pub(crate) facts: Mutex<HashMap<String, contracts::agent::Inbox>>,
    /// B50(c): the transcript file of each Agent and how far it has been read.
    pub(crate) transcripts: Mutex<HashMap<String, ReadCursor>>,
    /// B50(c): a watch on the folder of each Agent's transcript; the file system says when the file
    /// grew, so no timer decides `delivered`.
    pub(super) watches: Mutex<HashMap<String, crate::file_stream::Handle>>,
    pub(crate) observer: std::sync::OnceLock<InboxObserver>,
    /// OC8788d: told an Agent's transcript path each time the watch or a Signal finds it changed.
    pub(crate) grown: std::sync::OnceLock<GrownObserver>,
}

impl InboxState {
    pub(crate) fn fact(&self, agent: &str) -> Option<contracts::agent::Inbox> {
        let facts = self.facts.lock().unwrap_or_else(|e| e.into_inner());
        facts.get(agent).copied()
    }

    pub(crate) fn set(&self, agent: &str, state: contracts::agent::Inbox) {
        let mut facts = self.facts.lock().unwrap_or_else(|e| e.into_inner());
        let before = facts.insert(agent.to_owned(), state);
        if state == contracts::agent::Inbox::Mismatch && before != Some(state) {
            log::warn!(
                "agents: Agent {agent}: its Claude Code speaks a messaging protocol this build does not; notes to it stay pending"
            );
        }
    }

    /// A8686d: a removed Agent's inbox record goes with its node: its fact, its transcript and the
    /// watch on the transcript's folder.
    pub(crate) fn forget(&self, agent: &str) {
        let watch = self
            .watches
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(agent);
        // Dropped once the lock is free: the watch's own thread may be waiting for it.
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

    pub(crate) fn read_to(&self, agent: &str) -> u64 {
        self.cursor(agent)
            .map_or(0, |at| *at.lock().unwrap_or_else(|e| e.into_inner()))
    }

    /// B50(c): scan again from `from` (`read_to` before the write), for an entry Claude Code took up
    /// before its Message was in flight; that entry follows the write.
    pub(crate) fn rescan(self: &Arc<Self>, agent: &str, from: u64) {
        if let Some(at) = self.cursor(agent) {
            let mut at = at.lock().unwrap_or_else(|e| e.into_inner());
            *at = (*at).min(from);
        }
        self.scan(agent, &serde_json::Value::Null);
    }

    /// B50(c): scan again whenever the transcript at `path` changes. Claude Code records a taken-up
    /// message after the hook that follows its turn, so a Signal alone can come too early. The
    /// file is made after `SessionStart`, so the watch starts at the first scan that finds it.
    fn watch(self: &Arc<Self>, agent: &str, path: &Path) {
        let watching = self
            .watches
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .contains_key(agent);
        // Events name the real path, and a temp folder is a link on macOS.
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

    /// B50(c): on an Agent's Signal, tell the observer the ids its transcript newly records.
    pub(crate) fn scan(self: &Arc<Self>, agent: &str, payload: &serde_json::Value) {
        self.scan_using(agent, payload, claude_code::inbox::recorded);
    }

    pub(super) fn scan_using(
        self: &Arc<Self>,
        agent: &str,
        payload: &serde_json::Value,
        read: impl FnOnce(&Path, u64) -> (Vec<u32>, u64),
    ) {
        let file = {
            let mut files = self.transcripts.lock().unwrap_or_else(|e| e.into_inner());
            // Each transcript owns its I/O lock; the registry never waits for a scan.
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
        // The report stays under the transcript's lock, so a scan that reads later ids cannot
        // report them first: receipts reach the observer, and `message.delivered` the Bus, in
        // the order Claude Code recorded them (B3563c).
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
