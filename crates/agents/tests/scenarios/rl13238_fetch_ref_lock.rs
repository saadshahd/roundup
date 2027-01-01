use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use agents::worktree::Git;

use crate::u7693_remote_moved::{Pair, git};

struct Holding {
    dir: tempfile::TempDir,
}

impl Holding {
    fn new(repo: &Path) -> Self {
        let hook = repo.join(".git/hooks/reference-transaction");
        std::fs::create_dir_all(hook.parent().unwrap()).unwrap();
        std::fs::write(
            &hook,
            "#!/bin/sh\n[ \"$1\" = prepared ] && [ -n \"$HOLD_SECS\" ] && sleep \"$HOLD_SECS\"\nexit 0\n",
        )
        .unwrap();
        std::fs::set_permissions(&hook, std::os::unix::fs::PermissionsExt::from_mode(0o755))
            .unwrap();
        let dir = tempfile::tempdir().unwrap();
        let real = std::process::Command::new("sh")
            .args(["-c", "command -v git"])
            .output()
            .unwrap();
        let real = String::from_utf8_lossy(&real.stdout).trim().to_owned();
        let bin = dir.path().join("git");
        std::fs::write(
            &bin,
            format!(
                "#!/bin/sh\ncase \" $* \" in *\" fetch \"*) export HOLD_SECS=1.5;; esac\nexec '{real}' \"$@\"\n"
            ),
        )
        .unwrap();
        std::fs::set_permissions(&bin, std::os::unix::fs::PermissionsExt::from_mode(0o755))
            .unwrap();
        Self { dir }
    }

    fn runner(&self) -> Git {
        let mut path = std::ffi::OsString::from(self.dir.path());
        path.push(":");
        path.push(std::env::var_os("PATH").unwrap_or_default());
        Git::with_path(path)
    }
}

fn lock_of(pair: &Pair) -> PathBuf {
    pair.work.join(".git/refs/remotes/origin/main.lock")
}

fn origin_main(pair: &Pair) -> String {
    git(&pair.work, &["rev-parse", "origin/main"])
}

fn pushed(pair: &Pair, name: &str) -> String {
    pair.push_elsewhere(name);
    git(&pair.origin, &["rev-parse", "main"])
}

#[test]
fn rl13238a_a_worktree_fetch_succeeds_while_roundups_own_fetch_downloads() {
    let pair = Pair::new();
    let held = Holding::new(&pair.work);
    let worktree = pair.root.path().join("wt");
    git(
        &pair.work,
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "wt",
            &worktree.display().to_string(),
        ],
    );
    let new = pushed(&pair, "late.txt");
    let runner = held.runner();
    std::thread::scope(|scope| {
        let own = scope.spawn(|| runner.refresh(&pair.work));
        std::thread::sleep(Duration::from_millis(600));
        assert!(!lock_of(&pair).exists(), "roundup's fetch holds the ref");
        git(&worktree, &["fetch", "origin", "main"]);
        own.join().unwrap().unwrap();
    });
    assert_eq!(origin_main(&pair), new);
    assert!(
        git(&pair.work, &["for-each-ref", "refs/roundup"]).is_empty(),
        "no staged ref is left"
    );
}

#[test]
fn rl13238a_roundups_own_update_waits_for_a_held_lock_and_then_moves_the_ref() {
    let pair = Pair::new();
    let new = pushed(&pair, "late.txt");
    let lock = lock_of(&pair);
    std::fs::write(&lock, "").unwrap();
    let start = Instant::now();
    std::thread::scope(|scope| {
        scope.spawn(|| {
            std::thread::sleep(Duration::from_secs(1));
            std::fs::remove_file(&lock).unwrap();
        });
        Git::from_env().refresh(&pair.work).unwrap();
    });
    assert!(start.elapsed() >= Duration::from_millis(900));
    assert_eq!(origin_main(&pair), new);
}

#[test]
fn rl13238b_fetch_remote_main_succeeds_while_a_refresh_is_in_flight() {
    let pair = Pair::new();
    let held = Holding::new(&pair.work);
    let new = pushed(&pair, "late.txt");
    let runner = held.runner();
    std::thread::scope(|scope| {
        let own = scope.spawn(|| runner.refresh(&pair.work));
        std::thread::sleep(Duration::from_millis(600));
        let fetched = Git::from_env().fetch_remote_main(&pair.work).unwrap();
        assert_eq!(fetched.commits, 1);
        assert_eq!(origin_main(&pair), new);
        own.join().unwrap().unwrap();
    });
}

#[test]
fn rl13238b_a_lock_held_past_the_wait_fails_with_the_locks_cause() {
    let pair = Pair::new();
    let before = origin_main(&pair);
    pushed(&pair, "late.txt");
    std::fs::write(lock_of(&pair), "").unwrap();
    let error = Git::from_env().fetch_remote_main(&pair.work).unwrap_err();
    assert!(error.message.starts_with("remote_unreachable: "), "{error}");
    assert!(
        !error
            .message
            .starts_with("remote_unreachable: remote_unreachable"),
        "{error}"
    );
    assert!(error.message.contains("main.lock"), "{error}");
    std::fs::remove_file(lock_of(&pair)).unwrap();
    assert_eq!(origin_main(&pair), before);
    assert!(git(&pair.work, &["for-each-ref", "refs/roundup"]).is_empty());
}

#[test]
fn rl13238c_two_own_fetches_of_one_repository_both_succeed() {
    let pair = Pair::new();
    let held = Holding::new(&pair.work);
    let new = pushed(&pair, "late.txt");
    let runner = held.runner();
    std::thread::scope(|scope| {
        let both = [(); 2].map(|()| scope.spawn(|| runner.refresh(&pair.work)));
        for thread in both {
            thread.join().unwrap().unwrap();
        }
    });
    assert_eq!(origin_main(&pair), new);
}
