//! EP5: what the owner approved, kept per Extension folder beside the folder, never inside it.

use std::collections::BTreeMap;
use std::path::PathBuf;

use contracts::extension::Capability;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

use super::record;

#[derive(Serialize, Deserialize)]
struct Approved {
    name: String,
    uses: Vec<Capability>,
}

/// EP5: the record is one file for the Mac, so it is read at each check and changed under a lock;
/// with no file (a Host with no folder beside it) it is kept in memory.
pub(super) struct Approvals {
    path: Option<PathBuf>,
    kept: Mutex<BTreeMap<String, Approved>>,
}

impl Approvals {
    pub(super) fn load(path: Option<PathBuf>) -> Self {
        Self {
            path,
            kept: Mutex::default(),
        }
    }

    /// HU85: the set approved for `folder` under `name`, whatever it asks now.
    pub(super) fn approved_uses(&self, folder: &str, name: &str) -> Vec<Capability> {
        let uses = |approved: &BTreeMap<String, Approved>| {
            approved
                .get(folder)
                .filter(|approved| approved.name == name)
                .map(|approved| approved.uses.clone())
                .unwrap_or_default()
        };
        match &self.path {
            Some(path) => uses(&record::read(path)),
            None => uses(&self.kept.lock()),
        }
    }

    pub(super) fn forget(&self, folder: &str) -> std::io::Result<()> {
        let drop = |approved: &mut BTreeMap<String, Approved>| approved.remove(folder).is_some();
        match &self.path {
            Some(path) => record::update(path, drop),
            None => {
                drop(&mut self.kept.lock());
                Ok(())
            }
        }
    }

    /// `uses` is sorted and without repeats, as the manifest reader gives it. A failed write
    /// grants nothing, here or in another Daemon.
    pub(super) fn record(
        &self,
        folder: &str,
        name: &str,
        uses: &[Capability],
    ) -> std::io::Result<()> {
        let add = |approved: &mut BTreeMap<String, Approved>| {
            approved.insert(
                folder.to_owned(),
                Approved {
                    name: name.to_owned(),
                    uses: uses.to_vec(),
                },
            );
            true
        };
        match &self.path {
            Some(path) => record::update(path, add),
            None => {
                add(&mut self.kept.lock());
                Ok(())
            }
        }
    }
}

/// EP5: the capabilities asked and not yet granted, the set the App's prompt shows.
pub(super) fn waiting(uses: &[Capability], granted: &[Capability]) -> Vec<Capability> {
    let asked = uses.iter().copied();
    asked
        .filter(|capability| !granted.contains(capability))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ep5c_eight_threads_recording_at_once_all_succeed_and_every_daemon_holds_all() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("extension-approvals.json");
        let early = Approvals::load(Some(path.clone()));
        let uses = [Capability::Panel];
        std::thread::scope(|scope| {
            for index in 0..8 {
                let path = path.clone();
                scope.spawn(move || {
                    Approvals::load(Some(path))
                        .record(&format!("ext{index}"), "x", &uses)
                        .unwrap();
                });
            }
        });
        for index in 0..8 {
            assert_eq!(early.approved_uses(&format!("ext{index}"), "x"), uses);
        }
        let kept: BTreeMap<String, Approved> = record::read(&path);
        assert_eq!(kept.len(), 8);
    }

    #[test]
    fn ep5c_a_record_that_cannot_be_written_fails_and_grants_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("missing/extension-approvals.json");
        let approvals = Approvals::load(Some(path));
        let uses = [Capability::Panel];
        assert!(approvals.record("x", "x", &uses).is_err());
        assert!(approvals.approved_uses("x", "x").is_empty());
    }
}
