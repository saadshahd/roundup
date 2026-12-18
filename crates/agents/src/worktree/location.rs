//! WL8772a: where a local Project's new Worktrees and Spare Worktrees live.

use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};

use serde::{Deserialize, Serialize};
use sha2::Digest;

use super::{Git, canonical_path};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorktreeLocation {
    pub machine: Option<String>,
    pub repo: String,
}

impl Git {
    pub fn at(&self, location: Option<&WorktreeLocation>, project: &Path) -> (Self, PathBuf) {
        match location {
            None => (self.clone(), project.to_owned()),
            Some(at) => (self.on(at.machine.clone()), PathBuf::from(&at.repo)),
        }
    }

    pub(super) fn on(&self, machine: Option<String>) -> Self {
        Self {
            machine: Arc::new(RwLock::new(machine)),
            ..self.clone()
        }
    }

    /// WL8772a: `<root>/<project name>-<short hash>`, the folder of a local Project's new
    /// Worktrees and Spare Worktrees (WL8847a); `None` with no root or for a Project on a Machine.
    pub(crate) fn worktree_parent(&self, project: &Path) -> Option<PathBuf> {
        let local = self
            .machine
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .is_none();
        let root = self.worktree_root.as_ref().filter(|_| local)?;
        Some(root.join(folder_key(&canonical_path(project))))
    }

    pub(super) fn worktree_path(&self, project: &Path, id: &str) -> PathBuf {
        match self.worktree_parent(project) {
            Some(parent) => parent.join(format!("agent-{id}")),
            None => project
                .join(".roundup")
                .join("worktrees")
                .join(format!("agent-{id}")),
        }
    }
}

pub(super) fn folder_key(path: &Path) -> String {
    let digest = sha2::Sha256::digest(path.as_os_str().as_encoded_bytes());
    let hash: String = digest.iter().take(4).map(|b| format!("{b:02x}")).collect();
    let name = path
        .file_name()
        .map_or_else(|| "root".into(), |name| name.to_string_lossy());
    format!("{name}-{hash}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wl8772a_path_shape_names_the_project_and_its_path_hash() {
        let data = tempfile::tempdir().unwrap();
        let (one, two) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let git = Git::with_path("").with_worktree_root(data.path().join("worktrees"));
        let (a, b) = (
            git.worktree_path(one.path(), "1"),
            git.worktree_path(two.path(), "1"),
        );
        assert_ne!(a.parent(), b.parent());
        assert!(a.starts_with(data.path().join("worktrees")));
        assert!(!a.starts_with(one.path()));
        assert_eq!(a.file_name().unwrap(), "agent-1");
        let hash = a
            .parent()
            .unwrap()
            .file_name()
            .unwrap()
            .to_string_lossy()
            .into_owned();
        assert_eq!(hash.rsplit('-').next().unwrap().len(), 8);
        let unset = Git::with_path("").worktree_path(one.path(), "1");
        assert_eq!(unset, one.path().join(".roundup/worktrees/agent-1"));
    }
}
