use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use agents::worktree::Git;
use contracts::agent::{CompareTarget, OwnedGroupKey};

fn git(dir: &Path, args: &[&str]) -> String {
    git_at(dir, args, None)
}

fn git_at(dir: &Path, args: &[&str], date: Option<&str>) -> String {
    let mut command = std::process::Command::new("git");
    command.current_dir(dir).args(args);
    if let Some(date) = date {
        command
            .env("GIT_COMMITTER_DATE", date)
            .env("GIT_AUTHOR_DATE", date);
    }
    let output = command.output().unwrap();
    assert!(output.status.success(), "git {args:?}");
    String::from_utf8_lossy(&output.stdout).trim().to_owned()
}

fn commit(dir: &Path, message: &str, date: Option<&str>) {
    git(dir, &["add", "-A"]);
    git_at(
        dir,
        &[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "commit",
            "-q",
            "-m",
            message,
        ],
        date,
    );
}

fn write(dir: &Path, name: &str, text: &str) -> String {
    let path = dir.join(name);
    std::fs::write(&path, text).unwrap();
    path.display().to_string()
}

fn repo() -> (tempfile::TempDir, PathBuf) {
    let tmp = tempfile::tempdir().unwrap();
    let dir = std::fs::canonicalize(tmp.path()).unwrap();
    git(&dir, &["init", "-q", "-b", "main"]);
    write(&dir, "seed.txt", "seed\n");
    commit(&dir, "seed", Some("2020-01-01T00:00:00Z"));
    (tmp, dir)
}

fn key(dir: &Path, base_commit: &str) -> OwnedGroupKey {
    OwnedGroupKey {
        repo: dir.display().to_string(),
        branch: "main".into(),
        checkout: dir.display().to_string(),
        base_commit: base_commit.into(),
    }
}

#[test]
fn u8041a_the_start_commit_is_recorded_at_the_first_write_and_read_from_the_reflog_for_an_older_agent()
 {
    let (_tmp, dir) = repo();
    let seed = git(&dir, &["rev-parse", "HEAD"]);
    let mine = write(&dir, "mine.txt", "one\n");
    let (top, head) = Git::from_env().start_of(&mine).unwrap();
    assert_eq!((top, head), (dir.clone(), seed.clone()));

    let file = std::fs::File::options().write(true).open(&mine).unwrap();
    file.set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(1_609_459_200))
        .unwrap();
    commit(&dir, "mine", Some("2022-01-01T00:00:00Z"));
    let groups = Git::from_env().owned_groups(std::path::Path::new("/"), &[mine]);
    assert_eq!(groups[0].base, "since the Agent started");
    let files: Vec<_> = groups[0].files.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(files, ["mine.txt"]);
}

#[test]
fn u8041a_a_committed_change_on_the_default_branch_still_lists_with_its_lines() {
    let (_tmp, dir) = repo();
    let mine = write(&dir, "mine.txt", "one\ntwo\n");
    let starts = vec![(dir.clone(), git(&dir, &["rev-parse", "HEAD"]))];
    commit(&dir, "mine", None);
    let groups = Git::from_env().owned_groups_since(
        std::path::Path::new("/"),
        std::slice::from_ref(&mine),
        &starts,
    );
    assert_eq!(groups[0].base, "since the Agent started");
    assert_eq!(groups[0].files.len(), 1);
    assert_eq!(groups[0].files[0].line, Some(1));
    let open = write(&dir, "seed.txt", "seed\nmore\n");
    let groups =
        Git::from_env().owned_groups_since(std::path::Path::new("/"), &[mine, open], &starts);
    assert_eq!(groups[0].files.len(), 2);
}

#[test]
fn u8041a_a_file_with_no_remaining_difference_is_never_listed() {
    let (_tmp, dir) = repo();
    let starts = vec![(dir.clone(), git(&dir, &["rev-parse", "HEAD"]))];
    let seed = write(&dir, "seed.txt", "seed\n");
    let groups = Git::from_env().owned_groups_since(std::path::Path::new("/"), &[seed], &starts);
    assert!(groups.is_empty());
}

#[test]
fn u8041b_a_listed_file_always_shows_its_lines() {
    let (_tmp, dir) = repo();
    let mine = write(&dir, "mine.txt", "one\ntwo\n");
    let starts = vec![(dir.clone(), git(&dir, &["rev-parse", "HEAD"]))];
    commit(&dir, "mine", None);
    let edits = [mine];
    let groups = Git::from_env().owned_groups_since(std::path::Path::new("/"), &edits, &starts);
    let listed = &groups[0].files[0];
    let read = Git::from_env()
        .compare_group_file(
            &edits,
            &key(&dir, &groups[0].base_commit),
            &listed.path,
            CompareTarget::Tree,
            None,
        )
        .unwrap();
    assert!(read.status.is_some());
    assert!(
        matches!(&read.new, contracts::agent::FileContent::Text { text, .. } if text == "one\ntwo\n")
    );
}

#[test]
fn u8119a_the_readback_of_a_committed_change_on_the_default_branch_lists_its_files() {
    let (_tmp, dir) = repo();
    let mine = write(&dir, "mine.txt", "one\ntwo\n");
    let start = git(&dir, &["rev-parse", "HEAD"]);
    commit(&dir, "mine", None);
    let edits = [mine];
    let worktree = Git::from_env()
        .group_worktree(&edits, &key(&dir, &start), CompareTarget::Tree)
        .unwrap();
    assert_eq!(worktree.base, start);
}
