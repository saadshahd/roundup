//! LR8672a to LR8672c against a real `git`: a Project with a bare remote, its `main` behind
//! `origin/main`.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::process::Command;

use crate::worktree::fold::Changes;
use crate::worktree::{Git, Worktree};

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .current_dir(dir)
        .args([
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
}

fn write(dir: &Path, name: &str, text: &str) {
    std::fs::write(dir.join(name), text).unwrap();
}

struct Fixture {
    _root: tempfile::TempDir,
    project: PathBuf,
    other: PathBuf,
    worktree: Worktree,
}

/// `main` tracks `origin/main`; the Agent's Worktree branches from it.
fn fixture() -> Fixture {
    let root = tempfile::tempdir().unwrap();
    let remote = root.path().join("remote.git");
    let project = root.path().join("project");
    let other = root.path().join("other");
    for dir in [&remote, &project] {
        std::fs::create_dir_all(dir).unwrap();
    }
    git(&remote, &["init", "-q", "--bare", "-b", "main"]);
    git(&project, &["init", "-q", "-b", "main"]);
    write(&project, "a.txt", "1\n2\n3\n4\n5\n6\n7\n8\n");
    git(&project, &["add", "."]);
    git(&project, &["commit", "-qm", "init"]);
    git(
        &project,
        &["remote", "add", "origin", remote.to_str().unwrap()],
    );
    git(&project, &["push", "-q", "-u", "origin", "main"]);
    git(
        root.path(),
        &["clone", "-q", remote.to_str().unwrap(), "other"],
    );
    let path = root.path().join("agent");
    git(
        &project,
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "agent",
            path.to_str().unwrap(),
        ],
    );
    let worktree = Worktree {
        path,
        branch: "agent".into(),
        base: "main".into(),
        adopted: false,
        agent: None,
        location: None,
    };
    Fixture {
        _root: root,
        project,
        other,
        worktree,
    }
}

impl Fixture {
    /// `Git::state`, which the fold (WF8928) answers the same; only the fold judges `integrated`
    /// (U7371b, amended by WF8928d).
    fn state(&self) -> contracts::agent::WorktreeState {
        let git = Git::from_env();
        let state = git.state(&self.project, &self.worktree).unwrap();
        let folded = git.fold(&self.worktree).unwrap().state();
        assert_eq!(
            contracts::agent::WorktreeState {
                integrated: None,
                ..folded
            },
            state
        );
        state
    }

    /// What the Agent's commit lands as on `origin/main`, pushed from the other folder.
    fn land(&self, how: &str) {
        let other = &self.other;
        git(other, &["pull", "-q"]);
        match how {
            "merge" => {
                git(
                    other,
                    &["fetch", "-q", self.project.to_str().unwrap(), "agent"],
                );
                git(
                    other,
                    &["merge", "-q", "--no-ff", "-m", "merge", "FETCH_HEAD"],
                );
            }
            "squash" => {
                git(
                    other,
                    &["fetch", "-q", self.project.to_str().unwrap(), "agent"],
                );
                git(other, &["merge", "-q", "--squash", "FETCH_HEAD"]);
                git(other, &["commit", "-qm", "squash"]);
            }
            "cherry-pick" | "rebase" => {
                git(
                    other,
                    &["fetch", "-q", self.project.to_str().unwrap(), "agent"],
                );
                git(other, &["cherry-pick", "FETCH_HEAD"]);
            }
            _ => unreachable!(),
        }
        git(other, &["push", "-q"]);
        git(&self.project, &["fetch", "-q"]);
    }
}

#[test]
fn lr8672a_ahead_counts_only_commits_the_upstream_lacks() {
    for how in ["merge", "squash", "cherry-pick", "rebase"] {
        let f = fixture();
        write(&f.worktree.path, "b.txt", "b\n");
        git(&f.worktree.path, &["add", "."]);
        git(&f.worktree.path, &["commit", "-qm", "b"]);
        assert_eq!(f.state().ahead, 1, "{how}: before");
        f.land(how);
        assert_eq!(
            f.state().ahead,
            0,
            "{how}: local main is behind origin/main"
        );
    }
    let f = fixture();
    for name in ["b.txt", "c.txt"] {
        write(&f.worktree.path, name, name);
        git(&f.worktree.path, &["add", "."]);
        git(&f.worktree.path, &["commit", "-qm", name]);
    }
    git(&f.worktree.path, &["checkout", "-q", "agent"]);
    let first = git(&f.worktree.path, &["rev-parse", "HEAD~1"]);
    git(
        &f.other,
        &["fetch", "-q", f.project.to_str().unwrap(), "agent"],
    );
    git(&f.other, &["cherry-pick", &first]);
    git(&f.other, &["push", "-q"]);
    git(&f.project, &["fetch", "-q"]);
    assert_eq!(f.state().ahead, 1, "one landed, one not");
    git(&f.project, &["branch", "--unset-upstream", "main"]);
    assert_eq!(
        f.state().ahead,
        2,
        "no upstream: counted against the local Base"
    );
}

#[test]
fn lr8672g_a_second_count_over_the_same_commits_computes_no_patch_id() {
    let f = fixture();
    write(&f.worktree.path, "b.txt", "b\n");
    git(&f.worktree.path, &["add", "."]);
    git(&f.worktree.path, &["commit", "-qm", "b"]);
    write(&f.other, "b.txt", "not b\n");
    git(&f.other, &["add", "."]);
    git(&f.other, &["commit", "-qm", "c"]);
    git(&f.other, &["push", "-q"]);
    git(&f.project, &["fetch", "-q"]);
    let mut fold = Git::from_env().fold(&f.worktree).unwrap();
    let opened = fold.reads();
    assert!(opened.patches >= 2, "one commit a side is read: {opened:?}");
    let ahead = fold.state().ahead;
    fold.apply(&Changes {
        rescan: true,
        ..Changes::default()
    })
    .unwrap();
    let again = fold.reads();
    assert_eq!(again.counts, opened.counts + 1, "counted again");
    assert_eq!(again.patches, opened.patches, "no patch id computed again");
    assert_eq!((ahead, fold.state().ahead), (1, 1));
}

#[test]
fn lr8672h_an_upstream_commit_of_other_files_computes_no_patch_id() {
    let f = fixture();
    write(&f.worktree.path, "b.txt", "b\n");
    git(&f.worktree.path, &["add", "."]);
    git(&f.worktree.path, &["commit", "-qm", "b"]);
    for name in ["c.txt", "d.txt", "e.txt"] {
        write(&f.other, name, name);
        git(&f.other, &["add", "."]);
        git(&f.other, &["commit", "-qm", name]);
    }
    git(&f.other, &["push", "-q"]);
    git(&f.project, &["fetch", "-q"]);
    let fold = Git::from_env().fold(&f.worktree).unwrap();
    assert_eq!(fold.reads().patches, 1, "only the branch's own commit");
    assert_eq!(fold.state().ahead, 1);
}

#[test]
fn lr8672j_a_second_worktree_fold_reads_no_commit_again() {
    let f = fixture();
    write(&f.worktree.path, "b.txt", "b\n");
    git(&f.worktree.path, &["add", "."]);
    git(&f.worktree.path, &["commit", "-qm", "b"]);
    write(&f.other, "b.txt", "not b\n");
    git(&f.other, &["add", "."]);
    git(&f.other, &["commit", "-qm", "c"]);
    git(&f.other, &["push", "-q"]);
    git(&f.project, &["fetch", "-q"]);
    let git = Git::from_env();
    let opened = git.fold(&f.worktree).unwrap().reads();
    assert!(opened.shapes >= 2 && opened.patches >= 2, "{opened:?}");
    let again = git.fold(&f.worktree).unwrap().reads();
    assert_eq!((again.shapes, again.patches), (0, 0), "{again:?}");
}

#[test]
fn lr8672b_dirty_file_reverse_applying_on_upstream_is_landed() {
    let f = fixture();
    let edited = "1\n2\n3\n4\n5\n6\n7\nEIGHT\n";
    write(&f.worktree.path, "a.txt", edited);
    write(&f.worktree.path, "same.txt", "same\n");
    write(&f.worktree.path, "mine.txt", "mine\n");
    assert!(f.state().dirty);
    write(&f.other, "a.txt", "ONE\n2\n3\n4\n5\n6\n7\nEIGHT\n");
    write(&f.other, "same.txt", "same\n");
    git(&f.other, &["add", "."]);
    git(&f.other, &["commit", "-qm", "landed"]);
    git(&f.other, &["push", "-q"]);
    git(&f.project, &["fetch", "-q"]);
    let state = f.state();
    assert!(state.dirty, "mine.txt is not on origin/main");
    assert_eq!(state.landed, ["a.txt", "same.txt"]);
    std::fs::remove_file(f.worktree.path.join("mine.txt")).unwrap();
    let state = f.state();
    assert!(!state.dirty);
    assert_eq!(state.landed, ["a.txt", "same.txt"]);
}

#[test]
fn lr8672c_state_reads_fetched_upstream_while_a_write_holds() {
    let f = fixture();
    write(&f.worktree.path, "b.txt", "b\n");
    git(&f.worktree.path, &["add", "."]);
    git(&f.worktree.path, &["commit", "-qm", "b"]);
    f.land("cherry-pick");
    assert_eq!(
        git(&f.project, &["rev-list", "--count", "main..origin/main"]),
        "1"
    );
    let state = f.state();
    assert_eq!(state.ahead, 0);
}

#[test]
fn lr8672f_state_answers_within_500ms_while_a_removal_holds() {
    use std::os::unix::fs::PermissionsExt;
    let f = fixture();
    write(&f.worktree.path, "b.txt", "b\n");
    git(&f.worktree.path, &["add", "."]);
    git(&f.worktree.path, &["commit", "-qm", "b"]);
    f.land("cherry-pick");
    let gone = f.worktree.path.with_file_name("gone");
    git(
        &f.project,
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "gone",
            gone.to_str().unwrap(),
        ],
    );
    let gone = Worktree {
        path: gone,
        branch: "gone".into(),
        base: "main".into(),
        adopted: false,
        agent: None,
        location: None,
    };

    let tools = tempfile::tempdir().unwrap();
    let real = std::env::split_paths(&std::env::var_os("PATH").unwrap())
        .map(|dir| dir.join("git"))
        .find(|p| p.is_file())
        .unwrap();
    let hold = tools.path().join("hold");
    let started = tools.path().join("started");
    std::fs::write(&hold, "").unwrap();
    assert!(
        Command::new("mkfifo")
            .arg(&started)
            .status()
            .unwrap()
            .success()
    );
    let wrapper = tools.path().join("git");
    std::fs::write(
        &wrapper,
        format!(
            "#!/bin/sh\ncase \"$1 $2\" in\n\"worktree remove\")\n\
             echo > {started}\nwhile [ -e {hold} ]; do sleep 0.05; done\n\
             {real} \"$@\"; exit $?;;\nesac\nexec {real} \"$@\"\n",
            started = started.display(),
            hold = hold.display(),
            real = real.display(),
        ),
    )
    .unwrap();
    std::fs::set_permissions(&wrapper, std::fs::Permissions::from_mode(0o755)).unwrap();
    let mut path = std::ffi::OsString::from(tools.path());
    path.push(":");
    path.push(std::env::var_os("PATH").unwrap());
    let git_with_wrapper = Git::with_path(path);

    let removing = {
        let (git, project) = (git_with_wrapper.bounded(), f.project.clone());
        std::thread::spawn(move || git.remove_landed(&project, &gone))
    };
    std::fs::read_to_string(&started).unwrap();
    let began = std::time::Instant::now();
    let state = git_with_wrapper
        .bounded()
        .state(&f.project, &f.worktree)
        .unwrap();
    assert!(began.elapsed() < std::time::Duration::from_millis(500));
    assert_eq!(state.ahead, 0);
    assert!(!removing.is_finished(), "the removal is still running");
    std::fs::remove_file(&hold).unwrap();
    removing.join().unwrap().unwrap();
}

fn git_calls(kind: &str) -> u64 {
    rpc::busy::snapshot()
        .into_iter()
        .filter(|row| row.kind == contracts::BusyKind::Spawn && row.name == kind)
        .map(|row| row.calls)
        .sum()
}

/// (`git rev-parse`, `git hash-object`) children the closure starts.
fn reads<T>(run: impl FnOnce() -> T) -> (T, u64, u64) {
    let (rev, hash) = (git_calls("git rev-parse"), git_calls("git hash-object"));
    let out = run();
    (
        out,
        git_calls("git rev-parse") - rev,
        git_calls("git hash-object") - hash,
    )
}

const FILES: usize = 5;

/// An Agent whose Worktree holds `FILES` new files, listed once.
fn listed() -> (Fixture, Git) {
    let fx = fixture();
    git(&fx.project, &["remote", "set-head", "origin", "main"]);
    for at in 0..FILES {
        write(&fx.worktree.path, &format!("f{at}.txt"), "agent\n");
    }
    (fx, Git::from_env())
}

impl Fixture {
    fn list(&self, git: &Git) -> (Vec<contracts::agent::ChangedFile>, u64, u64) {
        reads(|| {
            git.files_against(&self.worktree.path, "main", None)
                .unwrap()
        })
    }
}

#[test]
fn ds9740c_a_second_call_over_an_unchanged_head_starts_no_git() {
    let (fx, git) = listed();
    let (_, first, _) = fx.list(&git);
    let (files, second, hashed) = fx.list(&git);
    assert_eq!(files.len(), FILES);
    assert!(first > FILES as u64, "a file costs a read: {first}");
    assert_eq!(second, 0, "no rev-parse on an unchanged head");
    assert_eq!(hashed, 0, "no hash-object on unchanged files");
}

#[test]
fn ds9740c_a_head_move_reads_each_file_once_more() {
    let (fx, git) = listed();
    fx.list(&git);
    git_in(&fx, &["add", "."]);
    git_in(&fx, &["commit", "-qm", "mine"]);
    let (_, moved, _) = fx.list(&git);
    assert!(moved > FILES as u64, "{moved}");
    let (_, again, _) = fx.list(&git);
    assert_eq!(again, 0);
}

fn git_in(fx: &Fixture, args: &[&str]) {
    git(&fx.worktree.path, args);
}

#[test]
fn ds9740c_an_edited_file_is_not_marked_from_the_old_read() {
    let fx = fixture();
    git(&fx.project, &["remote", "set-head", "origin", "main"]);
    write(&fx.other, "u.txt", "landed\n");
    git(&fx.other, &["add", "."]);
    git(&fx.other, &["commit", "-qm", "u"]);
    git(&fx.other, &["push", "-q"]);
    git(&fx.project, &["fetch", "-q"]);
    let git = Git::from_env();
    write(&fx.worktree.path, "u.txt", "agent1\n");
    let (before, _, _) = fx.list(&git);
    assert!(!before[0].landed);
    std::thread::sleep(std::time::Duration::from_millis(30));
    write(&fx.worktree.path, "u.txt", "landed\n");
    let (after, _, _) = fx.list(&git);
    assert!(after[0].landed);
}

#[test]
fn ds9740d_judged_is_bounded() {
    let fx = fixture();
    let git = Git::from_env();
    for at in 0..=crate::worktree::landed::KEPT {
        let name = format!("b{at}.txt");
        write(&fx.worktree.path, &name, "x\n");
        git.keep_blob(&fx.worktree.path, &name, "id");
    }
    let kept = git.landed.lock().unwrap().len();
    assert!(kept <= crate::worktree::landed::KEPT, "{kept}");
}
