use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use agents::worktree::{Git, Worktree};

fn git(dir: &Path, args: &[&str]) -> String {
    let out = std::process::Command::new("git")
        .current_dir(dir)
        .args(args)
        .output()
        .unwrap();
    assert!(out.status.success(), "git {args:?}: {out:?}");
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
}

fn repo(git_: &Git) -> (tempfile::TempDir, Worktree) {
    let dir = tempfile::tempdir().unwrap();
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
    let plan = git_.plan(dir.path(), "rn9318").unwrap();
    let worktree = git_.provision(dir.path(), &plan).unwrap();
    (dir, worktree)
}

fn vanishing_git(tools: &Path, folder: &Path) -> Git {
    let real = String::from_utf8(
        std::process::Command::new("which")
            .arg("git")
            .output()
            .unwrap()
            .stdout,
    )
    .unwrap();
    let wrapper = tools.join("git");
    std::fs::write(
        &wrapper,
        format!(
            "#!/bin/sh\nif [ \"$1\" = worktree ] && [ \"$2\" = prune ]; then rm -rf '{}'; fi\n\
             exec {} \"$@\"\n",
            folder.display(),
            real.trim()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&wrapper, std::fs::Permissions::from_mode(0o755)).unwrap();
    let mut path = std::ffi::OsString::from(tools);
    path.push(":");
    path.push(std::env::var_os("PATH").unwrap());
    Git::with_path(path)
}

fn gone(project: &Path, folder: &Path) {
    assert!(!folder.exists());
    assert!(
        !git(project, &["worktree", "list", "--porcelain"]).contains("agent-rn9318"),
        "git still lists the folder"
    );
    assert_eq!(git(project, &["branch", "--list", "roundup/*"]), "");
}

#[test]
fn rn9318a_a_removal_over_a_missing_path_succeeds() {
    for state in 1..=4 {
        let tools = tempfile::tempdir().unwrap();
        let plain = Git::from_env();
        let (dir, w) = repo(&plain);
        std::fs::write(w.path.join("unsaved"), "mine\n").unwrap();
        let git_ = match state {
            1 => {
                git(&w.path, &["add", "-A"]);
                std::fs::remove_dir_all(&w.path).unwrap();
                plain
            }
            2 => {
                std::fs::remove_dir_all(w.path.parent().unwrap()).unwrap();
                plain
            }
            3 => vanishing_git(tools.path(), &w.path),
            _ => {
                std::fs::remove_file(w.path.join(".git")).unwrap();
                plain
            }
        };
        let seen = AtomicBool::new(false);
        let aside = git_
            .remove_aside_tracked(dir.path(), &w, false, &seen)
            .unwrap_or_else(|err| panic!("state {state}: {err}"));
        if let Some(aside) = aside {
            agents::worktree::delete_aside(&aside).unwrap();
        }
        git(dir.path(), &["worktree", "prune"]);
        assert!(seen.load(Ordering::Relaxed));
        gone(dir.path(), &w.path);
        if state == 4 {
            assert!(!git(dir.path(), &["for-each-ref", "refs/roundup/saved"]).is_empty());
        }
    }
}

#[test]
fn rn9318b_a_failure_other_than_a_missing_path_still_returns_the_row() {
    let git_ = Git::from_env();
    let (dir, w) = repo(&git_);
    std::fs::write(w.path.join("unsaved"), "mine\n").unwrap();
    let parent: PathBuf = w.path.parent().unwrap().to_owned();
    let mut perms = std::fs::metadata(&parent).unwrap().permissions();
    perms.set_mode(0o500);
    std::fs::set_permissions(&parent, perms.clone()).unwrap();
    let seen = AtomicBool::new(false);
    let result = git_.remove_aside_tracked(dir.path(), &w, false, &seen);
    perms.set_mode(0o700);
    std::fs::set_permissions(&parent, perms).unwrap();
    if result.is_ok() {
        return;
    }
    assert!(seen.load(Ordering::Relaxed), "the failure is the delete's");
    assert!(w.path.exists(), "the folder returns");
}
