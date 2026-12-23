#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;
use std::path::Path;
use std::process::Command;

use git2::{IndexAddOption, Repository, RepositoryInitOptions, Signature};

use super::{Changes, Entry, Fold, Reads, UPSTREAM};
use crate::worktree::{Git, Worktree};

fn spawn_calls() -> u64 {
    rpc::busy::snapshot()
        .iter()
        .filter(|row| row.kind == contracts::BusyKind::Spawn)
        .map(|row| row.calls)
        .sum()
}

pub(crate) fn repository(dir: &Path) -> Repository {
    let mut options = RepositoryInitOptions::new();
    let repo = Repository::init_opts(dir, options.initial_head("main").unwrap()).unwrap();
    std::fs::write(dir.join("a.txt"), "a\n").unwrap();
    let mut index = repo.index().unwrap();
    index.add_all(["*"], IndexAddOption::DEFAULT, None).unwrap();
    index.write().unwrap();
    let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
    let who = Signature::now("t", "t@t").unwrap();
    repo.commit(Some("HEAD"), &who, &who, "init", &tree, &[])
        .unwrap();
    drop(tree);
    repo
}

pub(crate) fn worktree(path: &Path, branch: &str) -> Worktree {
    Worktree {
        path: path.to_owned(),
        branch: branch.into(),
        base: "main".into(),
        adopted: false,
        agent: None,
        location: None,
    }
}

fn folded(fold: &mut Fold, paths: &[&Path]) {
    fold.apply(&Changes {
        paths: paths.iter().map(|path| path.to_path_buf()).collect(),
        ..Changes::default()
    })
    .unwrap();
}

#[test]
fn wf8928a_one_file_in_fifty_worktrees_reads_fifty_paths() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let repo = repository(&root.join("project"));
    let mut folds: Vec<Fold> = (0..50)
        .map(|index| {
            let (name, path) = (format!("w{index}"), root.join(format!("w{index}")));
            repo.worktree(&name, &path, None).unwrap();
            Git::with_path("").fold(&worktree(&path, &name)).unwrap()
        })
        .collect();
    let opened: Vec<Reads> = folds.iter().map(Fold::reads).collect();
    let spawns = spawn_calls();

    for fold in &mut folds {
        let edited = fold.root.join("edited.txt");
        std::fs::write(&edited, "x").unwrap();
        folded(fold, &[&edited]);
        assert!(fold.state().dirty);
    }

    let read = |count: fn(&Reads) -> usize| -> usize {
        folds
            .iter()
            .zip(&opened)
            .map(|(fold, opened)| count(&fold.reads()) - count(opened))
            .sum()
    };
    assert_eq!(read(|reads| reads.paths), 50);
    assert_eq!(read(|reads| reads.scans), 0, "no full status");
    assert_eq!(spawn_calls(), spawns, "no child starts");
}

fn git(dir: &Path, args: &[&str]) -> std::process::Output {
    Command::new("git")
        .current_dir(dir)
        .args([
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "-c",
            "commit.gpgsign=false",
            "-c",
            "protocol.file.allow=always",
        ])
        .args(args)
        .output()
        .unwrap()
}

fn ok(dir: &Path, args: &[&str]) {
    let out = git(dir, args);
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

fn porcelain(dir: &Path) -> BTreeMap<String, Entry> {
    let out = git(
        dir,
        &["status", "--porcelain", "-z", "--untracked-files=all"],
    );
    let text = String::from_utf8(out.stdout).unwrap();
    let mut fields = text.split('\0').filter(|field| !field.is_empty());
    let mut entries = BTreeMap::new();
    while let Some(field) = fields.next() {
        let mut letters = field.chars();
        let (index, work) = (letters.next().unwrap(), letters.next().unwrap());
        let from = [index, work]
            .iter()
            .any(|letter| matches!(letter, 'R' | 'C'))
            .then(|| fields.next().unwrap().to_owned());
        entries.insert(field[3..].to_owned(), Entry { index, work, from });
    }
    entries
}

#[test]
fn wf8928c_git2_status_equals_porcelain_z_on_rename_untracked_submodule_conflict() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let (project, source) = (root.join("project"), root.join("source"));
    for repo in [&project, &source] {
        std::fs::create_dir(repo).unwrap();
        ok(repo, &["init", "-q", "-b", "main"]);
        std::fs::write(repo.join("a.txt"), "a\n").unwrap();
        std::fs::write(repo.join("c.txt"), "base\n").unwrap();
        ok(repo, &["add", "."]);
        ok(repo, &["commit", "-qm", "init"]);
    }
    let write = |name: &str, text: &str| {
        let path = project.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    };
    ok(&project, &["checkout", "-qb", "side"]);
    write("c.txt", "side\n");
    write("d.txt", "side\n");
    ok(&project, &["add", "."]);
    ok(&project, &["commit", "-qm", "side"]);
    ok(&project, &["checkout", "-q", "main"]);
    write("c.txt", "main\n");
    write("d.txt", "main\n");
    ok(&project, &["add", "."]);
    ok(&project, &["commit", "-qm", "main"]);
    assert!(!git(&project, &["merge", "-q", "side"]).status.success());
    ok(&project, &["mv", "a.txt", "renamed.txt"]);
    ok(
        &project,
        &["submodule", "add", "-q", source.to_str().unwrap(), "sub"],
    );
    std::fs::write(project.join("sub/a.txt"), "changed\n").unwrap();
    write("new.txt", "new\n");
    write("dir/nested.txt", "nested\n");

    std::fs::File::options()
        .write(true)
        .open(project.join("renamed.txt"))
        .unwrap()
        .set_modified(std::time::UNIX_EPOCH)
        .unwrap();
    let index = || std::fs::read(project.join(".git/index")).unwrap();
    let before = index();
    let mut fold = Git::with_path("")
        .fold(&worktree(&project, "main"))
        .unwrap();
    assert!(index() == before, "a read leaves the user's index alone");
    let expected = porcelain(&project);
    for (path, letters) in [
        ("renamed.txt", "R "),
        ("new.txt", "??"),
        ("sub", "AM"),
        ("c.txt", "UU"),
        ("d.txt", "AA"),
    ] {
        let entry = &expected[path];
        assert_eq!(format!("{}{}", entry.index, entry.work), letters, "{path}");
    }
    assert_eq!(fold.entries, expected, "a full read");

    std::fs::remove_file(project.join("renamed.txt")).unwrap();
    write("later/x.txt", "x\n");
    std::fs::remove_file(project.join("new.txt")).unwrap();
    folded(
        &mut fold,
        &[
            &project.join("renamed.txt"),
            &project.join("later"),
            &project.join("new.txt"),
        ],
    );
    assert_eq!(
        fold.entries,
        porcelain(&project),
        "changed paths read alone"
    );
}

#[test]
fn fe8927_a_burst_of_paths_keeps_one_past_the_limit() {
    let mut changes = Changes::default();
    for i in 0..super::PATHS * 4 {
        changes.note_path(Path::new(&format!("f{i}")));
    }
    assert_eq!(changes.paths.len(), super::PATHS + 1);
}

pub(crate) fn commit_file(
    repo: &Repository,
    parent: git2::Oid,
    name: &str,
    text: &str,
    message: &str,
) -> git2::Oid {
    let parent = repo.find_commit(parent).unwrap();
    let blob = repo.blob(text.as_bytes()).unwrap();
    let mut tree = repo.treebuilder(Some(&parent.tree().unwrap())).unwrap();
    tree.insert(name, blob, 0o100_644).unwrap();
    let tree = repo.find_tree(tree.write().unwrap()).unwrap();
    let who = Signature::now("t", "t@t").unwrap();
    repo.commit(None, &who, &who, message, &tree, &[&parent])
        .unwrap()
}

#[test]
fn lr8672i_a_count_reads_the_oldest_upstream_commits_only() {
    let dir = tempfile::tempdir().unwrap();
    let repo = repository(dir.path());
    let init = repo.head().unwrap().target().unwrap();
    let ours = commit_file(&repo, init, "b.txt", "b\n", "b");
    let ours = commit_file(&repo, ours, "c.txt", "c\n", "c");
    let mut theirs = commit_file(&repo, init, "b.txt", "b\n", "b, landed");
    let who = Signature::now("t", "t@t").unwrap();
    for _ in 0..UPSTREAM {
        let parent = repo.find_commit(theirs).unwrap();
        theirs = repo
            .commit(None, &who, &who, "u", &parent.tree().unwrap(), &[&parent])
            .unwrap();
    }
    theirs = commit_file(&repo, theirs, "c.txt", "c\n", "c, landed");
    repo.reference("refs/heads/agent", ours, true, "").unwrap();
    repo.reference("refs/remotes/origin/main", theirs, true, "")
        .unwrap();
    repo.remote("origin", "https://example.invalid/one.git")
        .unwrap();
    let mut config = repo.config().unwrap();
    config.set_str("branch.main.remote", "origin").unwrap();
    config
        .set_str("branch.main.merge", "refs/heads/main")
        .unwrap();
    repo.set_head("refs/heads/agent").unwrap();

    let fold = Git::from_env()
        .fold(&worktree(dir.path(), "agent"))
        .unwrap();

    assert_eq!(
        fold.state().ahead,
        1,
        "b landed oldest; c landed past the read"
    );
    let read = fold.reads().shapes;
    assert_eq!(
        read,
        UPSTREAM + 2,
        "the oldest upstream commits and the branch's two"
    );
}
