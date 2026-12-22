//! RM9142d (`scenarios/removal-failure-cause.md`): a folder's delete never counts against the
//! Git budget.
use super::removal::ASIDE_PREFIX;
use super::*;
use std::os::unix::fs::PermissionsExt;

/// A `git` on `PATH` whose `worktree remove` of a folder still on disk takes 4 s, as git deleting
/// gigabytes of build output on a loaded Mac does; every other command is real git.
fn slow_delete_git(tools: &Path) -> Git {
    let real = String::from_utf8(
        rpc::busy::command("which")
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
            "#!/bin/sh\nfor last; do :; done\n\
             if [ \"$1 $2\" = \"worktree remove\" ] && [ -d \"$last\" ]; then sleep 4; fi\n\
             exec {} \"$@\"\n",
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

#[test]
fn rm9142d_a_folder_delete_never_counts_against_the_git_budget() {
    let tools = tempfile::tempdir().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let git = slow_delete_git(tools.path());
    for args in [
        vec!["init", "-q", "-b", "main"],
        vec!["config", "user.email", "rm@example.com"],
        vec!["config", "user.name", "RM"],
        vec!["commit", "-q", "--allow-empty", "-m", "RM"],
    ] {
        git.run(dir.path(), &args).unwrap();
    }
    let plan = git.plan(dir.path(), "big").unwrap();
    let worktree = git.provision(dir.path(), &plan).unwrap();

    git.bounded().remove_landed(dir.path(), &worktree).unwrap();

    assert!(!worktree.path.exists());
    assert!(git.listed_at(dir.path(), &worktree.path).unwrap().is_none());
}

#[test]
fn rm9142d_a_daemon_start_deletes_what_a_stopped_delete_left() {
    let (dir, data) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let git = Git::from_env().with_worktree_root(data.path().to_owned());
    let parent = git.worktree_parent(dir.path()).unwrap();
    let left = parent.join(format!("{ASIDE_PREFIX}1-0"));
    let kept = parent.join("agent-7");
    std::fs::create_dir_all(left.join("target")).unwrap();
    std::fs::create_dir_all(&kept).unwrap();

    assert!(git.delete_leftovers(dir.path()).is_empty());

    assert!(!left.exists());
    assert!(kept.exists());
}

/// `count` folders in `dir`, each holding 200 files.
fn filled_folders(dir: &Path, count: usize) -> Vec<std::path::PathBuf> {
    (0..count)
        .map(|folder| {
            let path = dir.join(format!("large-{folder}"));
            std::fs::create_dir(&path).unwrap();
            for n in 0..200 {
                std::fs::write(path.join(n.to_string()), "").unwrap();
            }
            path
        })
        .collect()
}

#[test]
fn rm9142e_queued_folder_deletes_run_one_at_a_time_in_order() {
    let dir = tempfile::tempdir().unwrap();
    let large = filled_folders(dir.path(), 1).remove(0);
    let small = dir.path().join("small");
    std::fs::create_dir(&small).unwrap();

    delete_aside_later(large.clone());
    delete_aside_later(small.clone());
    // No deadline of its own: a background thread on a loaded Mac can wait minutes for a turn.
    while small.exists() {
        std::thread::sleep(std::time::Duration::from_millis(5));
    }

    assert!(!large.exists());
}

#[test]
fn rm9142e_a_waiting_delete_does_not_wait_for_the_queued_ones() {
    let dir = tempfile::tempdir().unwrap();
    let large = filled_folders(dir.path(), 10);
    let small = dir.path().join("small");
    std::fs::create_dir(&small).unwrap();

    for folder in &large {
        delete_aside_later(folder.clone());
    }
    delete_aside(&small).unwrap();

    assert!(!small.exists());
    assert!(large[9].exists());
}

#[test]
fn rb10138a_a_moved_branch_tip_restores_the_folder() {
    let tools = tempfile::tempdir().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let real = String::from_utf8(
        rpc::busy::command("which")
            .arg("git")
            .output()
            .unwrap()
            .stdout,
    )
    .unwrap();
    let real = real.trim();
    let wrapper = tools.path().join("git");
    std::fs::write(
        &wrapper,
        format!(
            "#!/bin/sh\n\
             if [ \"$1 $2\" = \"worktree remove\" ]; then\n\
             r={real}; p={project}\n\
             b=$($r -C \"$p\" for-each-ref --format='%(refname)' 'refs/heads/roundup/*' | head -n 1)\n\
             c=$($r -C \"$p\" commit-tree -m moved -p \"$b\" \"$b^{{tree}}\")\n\
             $r -C \"$p\" update-ref \"$b\" \"$c\"\n\
             fi\n\
             exec {real} \"$@\"\n",
            project = dir.path().display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&wrapper, std::fs::Permissions::from_mode(0o755)).unwrap();
    let mut path = std::ffi::OsString::from(tools.path());
    path.push(":");
    path.push(std::env::var_os("PATH").unwrap());
    let git = Git::with_path(path);
    for args in [
        vec!["init", "-q", "-b", "main"],
        vec!["config", "user.email", "rb@example.com"],
        vec!["config", "user.name", "RB"],
        vec!["commit", "-q", "--allow-empty", "-m", "RB"],
    ] {
        git.run(dir.path(), &args).unwrap();
    }
    let plan = git.plan(dir.path(), "moved").unwrap();
    let worktree = git.provision(dir.path(), &plan).unwrap();
    std::fs::write(worktree.path.join("late"), "late\n").unwrap();

    let result = git.remove_aside(dir.path(), &worktree, false);

    assert!(result.is_err());
    assert!(worktree.path.join("late").exists());
    let branches = git
        .run(dir.path(), &["branch", "--list", "roundup/*"])
        .unwrap();
    assert!(branches.contains("roundup/"));
}
