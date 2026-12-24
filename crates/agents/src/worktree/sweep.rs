use std::path::{Path, PathBuf};

use super::{Git, Worktree, delete_aside};

pub const DISK_FLOOR: u64 = 20 * 1_000_000_000;

pub trait Volume {
    fn free_bytes(&self) -> std::io::Result<u64>;
}

pub struct PathVolume(pub PathBuf);

impl Volume for PathVolume {
    fn free_bytes(&self) -> std::io::Result<u64> {
        let stat = rustix::fs::statvfs(&self.0)?;
        Ok(stat.f_bavail.saturating_mul(stat.f_frsize))
    }
}

pub struct Entry {
    pub id: String,
    pub worktree: Worktree,
    pub last_active: i64,
    pub ended: bool,
}

impl Git {
    pub fn sweep_ended(
        &self,
        project: &Path,
        mut entries: Vec<Entry>,
    ) -> (Vec<String>, Vec<String>) {
        entries.retain(|entry| entry.ended && entry.worktree.path.exists());
        entries.sort_by_key(|entry| entry.last_active);
        let (mut freed, mut failed) = (Vec::new(), Vec::new());
        for entry in entries {
            match self.release_ended(project, &entry.worktree) {
                Ok(Some(aside)) => {
                    if let Err(err) = delete_aside(&aside) {
                        failed.push(format!("{}: {err}", entry.id));
                    }
                    freed.push(entry.id);
                }
                Ok(None) => {}
                Err(err) => failed.push(format!("{}: {err}", entry.id)),
            }
        }
        (freed, failed)
    }

    pub fn sweep_low_disk(
        &self,
        project: &Path,
        volume: &dyn Volume,
        floor: u64,
        mut entries: Vec<Entry>,
    ) -> (Vec<String>, Vec<String>) {
        entries.retain(|entry| entry.ended);
        entries.sort_by_key(|entry| entry.last_active);
        let (mut freed, mut failed) = (Vec::new(), Vec::new());
        for entry in entries {
            match volume.free_bytes() {
                Ok(free) if free >= floor => break,
                Ok(_) => {}
                Err(err) => {
                    failed.push(format!("could not read the free space: {err}"));
                    break;
                }
            }
            match self.release_ended(project, &entry.worktree) {
                Ok(Some(aside)) => {
                    if let Err(err) = delete_aside(&aside) {
                        failed.push(format!("{}: {err}", entry.id));
                    }
                    freed.push(entry.id);
                }
                Ok(None) => {}
                Err(err) => failed.push(format!("{}: {err}", entry.id)),
            }
        }
        (freed, failed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    const GB: u64 = 1_000_000_000;

    fn git(dir: &Path, args: &[&str]) -> String {
        let out = Command::new("git")
            .current_dir(dir)
            .args(args)
            .output()
            .unwrap();
        assert!(out.status.success(), "{args:?}");
        String::from_utf8_lossy(&out.stdout).trim().to_owned()
    }

    struct Fake {
        base: u64,
        folders: Vec<PathBuf>,
    }

    impl Volume for Fake {
        fn free_bytes(&self) -> std::io::Result<u64> {
            let gone = self.folders.iter().filter(|p| !p.exists()).count() as u64;
            Ok(self.base + gone * 5 * GB)
        }
    }

    fn project(names: &[&str]) -> (tempfile::TempDir, Git, Vec<Worktree>) {
        let dir = tempfile::tempdir().unwrap();
        let git_ = Git::from_env();
        for args in [
            &["init", "-q", "-b", "main"][..],
            &["config", "user.email", "t@example.com"],
            &["config", "user.name", "T"],
        ] {
            git(dir.path(), args);
        }
        std::fs::write(dir.path().join("a"), "base\n").unwrap();
        git(dir.path(), &["add", "."]);
        git(dir.path(), &["commit", "-qm", "base"]);
        let worktrees = names
            .iter()
            .map(|name| {
                let plan = git_.plan(dir.path(), name).unwrap();
                let w = git_.provision(dir.path(), &plan).unwrap();
                std::fs::write(w.path.join(name), name).unwrap();
                git(&w.path, &["add", name]);
                git(&w.path, &["commit", "-qm", name]);
                w
            })
            .collect();
        (dir, git_, worktrees)
    }

    fn entry(id: &str, worktree: &Worktree, last_active: i64, ended: bool) -> Entry {
        Entry {
            id: id.into(),
            worktree: worktree.clone(),
            last_active,
            ended,
        }
    }

    #[test]
    fn af8717f_sweep_with_no_ended_folder_records_nothing() {
        let (dir, git_, w) = project(&["run"]);
        let volume = Fake {
            base: 0,
            folders: vec![],
        };
        let entries = vec![entry("run", &w[0], 1, false)];
        let (freed, failed) = git_.sweep_low_disk(dir.path(), &volume, DISK_FLOOR, entries);
        assert!(freed.is_empty() && failed.is_empty());
        let (freed, failed) = git_.sweep_low_disk(dir.path(), &volume, DISK_FLOOR, vec![]);
        assert!(freed.is_empty() && failed.is_empty());
    }

    #[test]
    fn af8717f_low_disk_deletes_ended_folders_oldest_first_until_the_floor() {
        let (dir, git_, w) = project(&["old", "mid", "new"]);
        let volume = Fake {
            base: 12 * GB,
            folders: w.iter().map(|w| w.path.clone()).collect(),
        };
        let entries = vec![
            entry("new", &w[2], 30, true),
            entry("old", &w[0], 10, true),
            entry("mid", &w[1], 20, true),
        ];
        let (freed, failed) = git_.sweep_low_disk(dir.path(), &volume, DISK_FLOOR, entries);
        assert_eq!((freed, failed), (vec!["old".into(), "mid".into()], vec![]));
        assert!(!w[0].path.exists() && !w[1].path.exists() && w[2].path.exists());
        for id in ["old", "mid"] {
            git(
                dir.path(),
                &["rev-parse", &format!("refs/roundup/saved/{id}")],
            );
        }
    }

    #[test]
    fn af8717f_low_disk_never_deletes_a_running_agents_folder() {
        let (dir, git_, w) = project(&["run", "gone"]);
        let volume = Fake {
            base: 0,
            folders: w.iter().map(|w| w.path.clone()).collect(),
        };
        let entries = vec![entry("run", &w[0], 1, false), entry("gone", &w[1], 2, true)];
        let (freed, _) = git_.sweep_low_disk(dir.path(), &volume, DISK_FLOOR, entries);
        assert_eq!(freed, vec!["gone".to_string()]);
        assert!(w[0].path.exists() && !w[1].path.exists());
        assert!(volume.free_bytes().unwrap() < DISK_FLOOR);
    }

    #[test]
    fn sweep_ended_releases_missed_ended_folder_above_disk_floor() {
        let (dir, git_, w) = project(&["run", "missed"]);
        let volume = Fake {
            base: 100 * GB,
            folders: w.iter().map(|w| w.path.clone()).collect(),
        };
        assert!(volume.free_bytes().unwrap() > DISK_FLOOR);
        let entries = vec![
            entry("run", &w[0], 1, false),
            entry("missed", &w[1], 2, true),
        ];
        let (freed, failed) = git_.sweep_ended(dir.path(), entries);
        assert_eq!((freed, failed), (vec!["missed".into()], vec![]));
        assert!(w[0].path.exists() && !w[1].path.exists());
        git(dir.path(), &["rev-parse", "refs/roundup/saved/missed"]);
    }
}
