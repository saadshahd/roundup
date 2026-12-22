#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::Path;

use git2::{Oid, Repository};

use super::{Commits, SCHEMA};
use crate::worktree::Git;
use crate::worktree::fold::tests::{commit_file, repository, worktree};
use crate::worktree::fold::{Changes, Reads};

struct Fixture {
    repo: Repository,
    init: Oid,
    ours: Oid,
}

fn landed(dir: &Path) -> Fixture {
    let repo = repository(dir);
    let init = repo.head().unwrap().target().unwrap();
    let ours = commit_file(&repo, init, "b.txt", "b\n", "b");
    let theirs = commit_file(&repo, init, "b.txt", "b\n", "b, landed");
    repo.reference("refs/heads/main", ours, true, "").unwrap();
    repo.reference("refs/remotes/origin/main", theirs, true, "")
        .unwrap();
    repo.remote("origin", "https://example.invalid/one.git")
        .unwrap();
    let mut config = repo.config().unwrap();
    config.set_str("branch.main.remote", "origin").unwrap();
    config
        .set_str("branch.main.merge", "refs/heads/main")
        .unwrap();
    Fixture { repo, init, ours }
}

fn computed(reads: Reads) -> (usize, usize, usize) {
    (reads.patches, reads.shapes, reads.integrated)
}

#[test]
fn gf11663a_a_fold_after_restart_reads_no_patch_id() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let project = root.join("project");
    let fixture = landed(&project);
    fixture
        .repo
        .branch(
            "agent",
            &fixture.repo.find_commit(fixture.ours).unwrap(),
            true,
        )
        .unwrap();
    fixture.repo.set_head("refs/heads/agent").unwrap();
    let db = root.join("agents.db");
    rusqlite::Connection::open(&db)
        .unwrap()
        .execute_batch(SCHEMA)
        .unwrap();

    let first = Git::with_path("");
    first.keep_facts(&db);
    let first = first.fold(&worktree(&project, "agent")).unwrap();
    assert!(
        first.reads().patches > 0,
        "the first fold computes patch ids"
    );

    let second = Git::with_path("");
    second.keep_facts(&db);
    let second = second.fold(&worktree(&project, "agent")).unwrap();
    assert_eq!(computed(second.reads()), (0, 0, 0));
    assert_eq!(second.state(), first.state());
}

#[test]
fn gf11663b_an_unrelated_remote_ref_move_computes_no_fact() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let project = root.join("project");
    let fixture = landed(&project);
    let git = Git::with_path("");
    let mut folds = Vec::new();
    for n in 0..41 {
        let name = format!("w{n}");
        let path = root.join(&name);
        fixture.repo.worktree(&name, &path, None).unwrap();
        folds.push(git.fold(&worktree(&path, &name)).unwrap());
    }
    let before: Vec<_> = folds
        .iter()
        .map(|fold| (fold.state(), fold.reads()))
        .collect();
    assert!(before.iter().any(|(_, reads)| reads.integrated > 0));

    fixture
        .repo
        .reference("refs/remotes/origin/x", fixture.init, true, "")
        .unwrap();
    for fold in &mut folds {
        fold.apply(&Changes {
            refs: true,
            ..Default::default()
        })
        .unwrap();
    }
    for (fold, (state, reads)) in folds.iter().zip(&before) {
        assert_eq!(&fold.state(), state);
        assert_eq!(fold.reads().patches, reads.patches);
        assert_eq!(fold.reads().shapes, reads.shapes);
        assert_eq!(fold.reads().integrated, reads.integrated);
    }
}

fn integrated(commits: &Commits, repo: &Repository, tip: Oid, target: Oid) -> (bool, Reads) {
    let mut reads = Reads::default();
    let answer = commits.integrated(repo, &mut reads, tip, target).unwrap();
    (answer, reads)
}

#[test]
fn gf11663c_a_changed_tip_or_target_id_is_a_new_fact() {
    let dir = tempfile::tempdir().unwrap();
    let fixture = landed(dir.path());
    let (repo, init) = (&fixture.repo, fixture.init);
    let db = dir.path().join("facts.db");
    rusqlite::Connection::open(&db)
        .unwrap()
        .execute_batch(SCHEMA)
        .unwrap();
    let commits = Commits::default();
    commits.store(&db);

    let tip = commit_file(repo, init, "c.txt", "c\n", "c");
    let (answer, reads) = integrated(&commits, repo, tip, init);
    assert_eq!((answer, reads.integrated), (false, 1));
    assert_eq!(integrated(&commits, repo, tip, init).1.integrated, 0);

    let target = commit_file(repo, init, "d.txt", "d\n", "d");
    assert_eq!(integrated(&commits, repo, tip, target).1.integrated, 1);
    let longer = commit_file(repo, tip, "e.txt", "e\n", "e");
    assert_eq!(integrated(&commits, repo, longer, init).1.integrated, 1);

    let restarted = Commits::default();
    restarted.store(&db);
    let (answer, reads) = integrated(&restarted, repo, tip, init);
    assert_eq!((answer, reads.integrated), (false, 0));
}

#[test]
fn gf11663c_a_rebased_branch_is_integrated_only_once_its_patches_are_in_target() {
    let dir = tempfile::tempdir().unwrap();
    let fixture = landed(dir.path());
    let (repo, init) = (&fixture.repo, fixture.init);
    let commits = Commits::default();

    let target = commit_file(repo, init, "x.txt", "x\n", "x");
    let branch = commit_file(repo, init, "b.txt", "b\n", "b");
    assert!(!integrated(&commits, repo, branch, target).0);

    let target = commit_file(repo, target, "b.txt", "b\n", "b, landed");
    assert!(integrated(&commits, repo, branch, target).0);

    let rebased = commit_file(repo, init, "x.txt", "x\n", "x");
    let rebased = commit_file(repo, rebased, "b.txt", "b\n", "b, rebased");
    assert!(integrated(&commits, repo, rebased, target).0);
}

#[test]
fn gf11663d_the_table_stays_at_its_cap_and_a_dropped_fact_is_recomputed() {
    let dir = tempfile::tempdir().unwrap();
    let fixture = landed(dir.path());
    let repo = &fixture.repo;
    let commits = Commits::in_memory(3);
    let mut tip = fixture.init;
    let mut made = Vec::new();
    for n in 0..5 {
        tip = commit_file(repo, tip, &format!("f{n}.txt"), "x\n", "f");
        made.push(tip);
    }
    let mut first = Reads::default();
    let value = commits.shape(repo, made[0], &mut first).unwrap();
    for oid in &made[1..] {
        commits.shape(repo, *oid, &mut Reads::default()).unwrap();
    }
    assert_eq!(commits.rows(), 3);

    let mut again = Reads::default();
    assert_eq!(commits.shape(repo, made[0], &mut again).unwrap(), value);
    assert_eq!(again.shapes, 1);
}
