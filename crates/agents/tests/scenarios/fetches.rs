use std::ffi::OsString;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Command;

use agents::worktree::Git;

use crate::common::until_holds;

pub struct Fetches {
    bin: tempfile::TempDir,
    path: OsString,
}

impl Fetches {
    pub fn new() -> Self {
        Self::over(std::env::var_os("PATH").unwrap())
    }

    pub fn over(path: OsString) -> Self {
        let bin = tempfile::tempdir().unwrap();
        let program = bin.path().join("git");
        let script = format!(
            "#!/bin/sh\nfor a in \"$@\"; do [ \"$a\" = fetch ] && echo $$ >> '{}' && break; done\nPATH='{}'\nexec git \"$@\"\n",
            bin.path().join("pids").display(),
            path.display()
        );
        std::fs::write(&program, script).unwrap();
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
        Self { bin, path }
    }

    pub fn git(&self) -> Git {
        let mut path = OsString::from(self.bin.path());
        path.push(":");
        path.push(&self.path);
        Git::with_path(path)
    }

    pub async fn ended(&self, repo: &Path, count: usize) {
        let has_origin = Command::new("git")
            .args(["remote", "get-url", "origin"])
            .current_dir(repo)
            .output()
            .unwrap()
            .status
            .success();
        if !has_origin {
            let seen = std::fs::read_to_string(self.bin.path().join("pids"))
                .unwrap_or_default()
                .lines()
                .count();
            panic!("{seen} fetches seen, {count} expected: the repository has no origin remote");
        }
        until_holds(&format!("{count} fetches ended"), || {
            let pids = std::fs::read_to_string(self.bin.path().join("pids")).unwrap_or_default();
            pids.lines().count() == count && pids.lines().all(gone)
        })
        .await;
    }
}

fn gone(pid: &str) -> bool {
    let pid = rustix::process::Pid::from_raw(pid.parse().unwrap()).unwrap();
    rustix::process::test_kill_process(pid).is_err()
}

#[tokio::test]
#[should_panic(expected = "0 fetches seen, 2 expected")]
async fn lr8672k_a_fixture_without_a_fetch_fails_naming_the_counts() {
    let repo = tempfile::tempdir().unwrap();
    Command::new("git")
        .args(["init", "-q"])
        .current_dir(repo.path())
        .status()
        .unwrap();
    Fetches::new().ended(repo.path(), 2).await;
}
