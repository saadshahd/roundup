use std::path::{Path, PathBuf};

use agents::worktree::Git;
use contracts::agent::Adoptable;
use serde_json::Value;

use crate::common::Fixture;

fn git(dir: &Path, args: &[&str]) -> String {
    let output = std::process::Command::new("git")
        .current_dir(dir)
        .args(args)
        .output()
        .unwrap();
    assert!(output.status.success(), "git {args:?}");
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn tree_in(f: &Fixture, trees: &Path, branch: &str) -> PathBuf {
    std::fs::create_dir_all(trees).unwrap();
    let path = trees.join(branch);
    git(
        f.dir.path(),
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            branch,
            &path.to_string_lossy(),
        ],
    );
    std::fs::canonicalize(path).unwrap()
}

#[tokio::test]
async fn g15_row_changed_equals_git_diff_stat() {
    let f = Fixture::in_git_project("sleep 30", Git::from_env());
    let trees = f.dir.path().join("trees");
    let path = tree_in(&f, &trees, "job");
    std::fs::write(path.join("a.txt"), "a").unwrap();
    git(&path, &["add", "a.txt"]);
    git(&path, &["commit", "-q", "-m", "a"]);
    std::fs::write(path.join("README.md"), "changed\n").unwrap();
    std::fs::write(path.join("loose.txt"), "untracked").unwrap();
    let rows: Vec<Adoptable> = serde_json::from_value::<Value>(
        serde_json::to_value(f.agents.adoptable(&f.ctx()).await.unwrap()).unwrap(),
    )
    .and_then(serde_json::from_value)
    .unwrap();
    let stat = git(&path, &["diff", "--stat", "main"]);
    let files = stat.lines().count() - 1;
    assert_eq!(usize::try_from(rows[0].changed).unwrap(), files);
    assert!(files >= 1);
}
