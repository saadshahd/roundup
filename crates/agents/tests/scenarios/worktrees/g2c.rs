use crate::common::init_repo;

use super::*;

pub(super) struct Remote {
    _dir: tempfile::TempDir,
    root: PathBuf,
    pub(super) project: PathBuf,
}

impl Remote {
    pub(super) fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let seed = root.join("seed");
        std::fs::create_dir(&seed).unwrap();
        init_repo(&seed);
        git_output(&root, &["clone", "-q", "--bare", "seed", "origin.git"]);
        git_output(&root, &["clone", "-q", "origin.git", "project"]);
        let project = root.join("project");
        git_output(&project, &["config", "user.email", "roundup@example.com"]);
        git_output(&project, &["config", "user.name", "roundup"]);
        Self {
            _dir: dir,
            root,
            project,
        }
    }

    pub(super) fn push_commit(&self, branch: &str) -> String {
        let other = self.root.join("other");
        if !other.exists() {
            git_output(&self.root, &["clone", "-q", "origin.git", "other"]);
            git_output(&other, &["config", "user.email", "roundup@example.com"]);
            git_output(&other, &["config", "user.name", "roundup"]);
        }
        git_output(&other, &["fetch", "-q", "origin"]);
        let exists = git_output(
            &other,
            &["branch", "-r", "--list", &format!("origin/{branch}")],
        );
        if exists.trim().is_empty() {
            git_output(&other, &["checkout", "-q", "-b", branch, "origin/main"]);
        } else {
            git_output(
                &other,
                &["checkout", "-q", "-B", branch, &format!("origin/{branch}")],
            );
        }
        git_output(
            &other,
            &["commit", "-q", "--allow-empty", "-m", "remote work"],
        );
        git_output(&other, &["push", "-q", "origin", branch]);
        git_output(&other, &["rev-parse", "HEAD"]).trim().to_owned()
    }

    pub(super) fn head(&self) -> String {
        git_output(&self.project, &["rev-parse", "HEAD"])
            .trim()
            .to_owned()
    }

    fn plan(&self, branch: Option<&str>) -> String {
        let git = Git::with_path(std::env::var("PATH").unwrap());
        git.refresh(&self.project).unwrap();
        git.plan_on(&self.project, "1", branch).unwrap().commit
    }
}

#[test]
fn g2c_an_existing_branch_starts_at_its_own_tip() {
    let r = Remote::new();
    git_output(&r.project, &["branch", "topic"]);
    git_output(
        &r.project,
        &["commit", "-q", "--allow-empty", "-m", "local"],
    );
    git_output(&r.project, &["branch", "-f", "topic", "HEAD~1"]);
    let tip = git_output(&r.project, &["rev-parse", "topic"])
        .trim()
        .to_owned();
    r.push_commit("main");
    r.push_commit("topic");
    assert_eq!(r.plan(Some("topic")), tip);
}

#[test]
fn g2c_a_named_branch_on_origin_starts_at_origin_tip() {
    let r = Remote::new();
    let tip = r.push_commit("feature");
    assert_ne!(tip, r.head());
    assert_eq!(r.plan(Some("feature")), tip);
}

#[test]
fn g2c_a_checkout_behind_its_upstream_starts_at_the_upstream_tip() {
    let r = Remote::new();
    let tip = r.push_commit("main");
    assert_eq!(r.plan(None), tip);
    assert_eq!(r.plan(Some("fresh-name")), tip);
}

#[test]
fn g2c_a_checkout_ahead_of_its_upstream_starts_at_head() {
    let r = Remote::new();
    r.push_commit("main");
    git_output(&r.project, &["pull", "-q", "--ff-only"]);
    git_output(
        &r.project,
        &["commit", "-q", "--allow-empty", "-m", "local"],
    );
    assert_eq!(r.plan(None), r.head());
    git_output(&r.project, &["remote", "remove", "origin"]);
    assert_eq!(r.plan(None), r.head());
}

#[test]
fn g2c_the_project_checkout_is_left_untouched() {
    let r = Remote::new();
    r.push_commit("main");
    std::fs::write(r.project.join("scratch"), "x").unwrap();
    let before = (
        r.head(),
        git_output(&r.project, &["symbolic-ref", "HEAD"]),
        git_output(&r.project, &["status", "--porcelain=v2"]),
        git_output(&r.project, &["ls-files", "-s"]),
    );
    r.plan(None);
    let after = (
        r.head(),
        git_output(&r.project, &["symbolic-ref", "HEAD"]),
        git_output(&r.project, &["status", "--porcelain=v2"]),
        git_output(&r.project, &["ls-files", "-s"]),
    );
    assert_eq!(before, after);
}
