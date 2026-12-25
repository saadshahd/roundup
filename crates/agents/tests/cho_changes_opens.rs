#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use agents::worktree::{Before, Git};
use contracts::agent::{CompareTarget, FileContent, OwnedGroup, OwnedGroupKey};
use std::path::{Path, PathBuf};

fn git(dir: &Path, args: &[&str]) -> bool {
    std::process::Command::new("git")
        .current_dir(dir)
        .args([
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "-c",
            "protocol.file.allow=always",
        ])
        .args(args)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .unwrap()
        .success()
}

fn put(dir: &Path, name: &str, bytes: &[u8]) {
    let p = dir.join(name);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, bytes).unwrap();
}

struct Shop {
    _t: tempfile::TempDir,
    root: PathBuf,
    work: PathBuf,
    before: Before,
}

fn shop() -> Shop {
    let t = tempfile::tempdir().unwrap();
    let root = std::fs::canonicalize(t.path()).unwrap();
    assert!(git(
        &root,
        &["init", "-q", "--bare", "-b", "main", "origin.git"]
    ));
    assert!(git(&root, &["clone", "-q", "origin.git", "main"]));
    let main = root.join("main");
    for n in ["docs/a.md", "docs/b.md", "docs/c.md", "keep.txt"] {
        put(&main, n, b"one\ntwo\nthree\nfour\nfive\nsix\n");
    }
    git(&main, &["add", "-A"]);
    git(&main, &["commit", "-qm", "seed"]);
    git(&main, &["push", "-qu", "origin", "main"]);
    git(&main, &["remote", "set-head", "origin", "main"]);
    let work = root.join("tree");
    assert!(git(
        &main,
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "own/x",
            work.to_str().unwrap()
        ]
    ));
    let before = Git::from_env().list_before(&work, &[]);
    Shop {
        _t: t,
        root,
        work,
        before,
    }
}

fn listed(s: &Shop, act: impl FnOnce(&Shop)) -> (Git, Vec<String>, Vec<OwnedGroup>) {
    let g = Git::from_env();
    act(s);
    let edits = g.changed_since(&s.before);
    let groups = g.owned_groups_since(&s.root, &edits, &s.before.starts);
    (g, edits, groups)
}

fn key_of(gr: &OwnedGroup) -> OwnedGroupKey {
    OwnedGroupKey {
        repo: gr.repo.clone(),
        branch: gr.branch.clone(),
        checkout: gr.checkout.clone(),
        base_commit: gr.base_commit.clone(),
    }
}

fn refused(g: &Git, edits: &[String], groups: &[OwnedGroup]) -> Vec<String> {
    groups
        .iter()
        .flat_map(|gr| {
            gr.files
                .iter()
                .filter_map(|f| {
                    g.compare_group_file(
                        edits,
                        &key_of(gr),
                        &f.path,
                        CompareTarget::Tree,
                        f.from.as_deref(),
                    )
                    .err()
                    .map(|e| format!("{}: {}", f.path, e.message))
                })
                .collect::<Vec<_>>()
        })
        .collect()
}

fn edit(s: &Shop) {
    put(&s.work, "docs/a.md", b"one\nTWO\n");
}

#[test]
fn cho1a_a_listed_file_still_opens_after_the_branch_moves() {
    let moves: [(&str, &[&str]); 3] = [
        ("switch", &["checkout", "-qb", "hand/two"]),
        ("rename", &["branch", "-m", "hand/named"]),
        ("detach", &["checkout", "-q", "--detach"]),
    ];
    let failed: Vec<_> = moves
        .iter()
        .filter_map(|(name, args)| {
            let s = shop();
            let (g, edits, groups) = listed(&s, edit);
            assert_eq!(groups[0].files.len(), 1);
            assert!(git(&s.work, args));
            let r = refused(&g, &edits, &groups);
            (!r.is_empty()).then_some((*name, r))
        })
        .collect();
    assert!(failed.is_empty(), "{failed:#?}");
}

#[test]
fn cho1a_a_checkout_the_agent_did_not_write_in_is_refused() {
    let s = shop();
    let (g, edits, groups) = listed(&s, edit);
    let mut key = key_of(&groups[0]);
    key.checkout = s.root.join("main").display().to_string();
    let err = g
        .compare_group_file(&edits, &key, "docs/a.md", CompareTarget::Tree, None)
        .unwrap_err();
    assert!(err.message.starts_with("unsafe_path"), "{}", err.message);
    let mut key = key_of(&groups[0]);
    key.base_commit = "0".repeat(40);
    let err = g
        .compare_group_file(&edits, &key, "docs/a.md", CompareTarget::Tree, None)
        .unwrap_err();
    assert!(err.message.starts_with("unsafe_path"), "{}", err.message);
}

#[test]
fn cho1a_a_file_that_no_longer_differs_says_so() {
    let s = shop();
    let (g, edits, groups) = listed(&s, edit);
    put(&s.work, "docs/a.md", b"one\ntwo\nthree\nfour\nfive\nsix\n");
    let read = g
        .compare_group_file(
            &edits,
            &key_of(&groups[0]),
            "docs/a.md",
            CompareTarget::Tree,
            None,
        )
        .unwrap();
    assert_eq!(read.status, None);
}

#[test]
fn cho1b_every_listed_entry_opens() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    type Act = Box<dyn Fn(&Shop)>;
    let acts: Vec<(&str, Act)> = vec![
        (
            "new symlink",
            Box::new(|s| symlink("keep.txt", s.work.join("link")).unwrap()),
        ),
        (
            "folder replaced by a file",
            Box::new(|s| {
                std::fs::remove_dir_all(s.work.join("docs")).unwrap();
                put(&s.work, "docs", b"file\n")
            }),
        ),
        (
            "submodule",
            Box::new(|s| {
                assert!(git(
                    &s.work,
                    &[
                        "submodule",
                        "add",
                        "-q",
                        s.root.join("origin.git").to_str().unwrap(),
                        "sub"
                    ]
                ))
            }),
        ),
        (
            "nested repository",
            Box::new(|s| {
                put(&s.work, "inner/x.txt", b"x\n");
                assert!(git(&s.work.join("inner"), &["init", "-q"]))
            }),
        ),
        (
            "5 MiB of text",
            Box::new(|s| {
                put(
                    &s.work,
                    "big.txt",
                    "line of text\n".repeat(410_000).as_bytes(),
                )
            }),
        ),
        (
            "no permission",
            Box::new(|s| {
                put(&s.work, "locked.txt", b"x\n");
                std::fs::set_permissions(
                    s.work.join("locked.txt"),
                    std::fs::Permissions::from_mode(0o0),
                )
                .unwrap()
            }),
        ),
    ];
    let failed: Vec<_> = acts
        .iter()
        .filter_map(|(name, act)| {
            let s = shop();
            let (g, edits, groups) = listed(&s, |s| act(s));
            let r = refused(&g, &edits, &groups);
            (!r.is_empty()).then_some((*name, r))
        })
        .collect();
    assert!(failed.is_empty(), "{failed:#?}");
}

#[test]
fn cho1b_each_entry_shows_its_own_text() {
    use std::os::unix::fs::symlink;
    let s = shop();
    let (g, edits, groups) = listed(&s, |s| {
        symlink("keep.txt", s.work.join("link")).unwrap();
        put(
            &s.work,
            "big.txt",
            "line of text\n".repeat(410_000).as_bytes(),
        );
        put(&s.work, "inner/x.txt", b"x\n");
        assert!(git(&s.work.join("inner"), &["init", "-q"]));
    });
    let read = |path: &str| {
        g.compare_group_file(&edits, &key_of(&groups[0]), path, CompareTarget::Tree, None)
            .unwrap()
    };
    assert!(matches!(read("link").new, FileContent::Text { text, .. } if text == "keep.txt"));
    assert!(matches!(
        read("big.txt").new,
        FileContent::Unshown {
            why: contracts::agent::Unshown::Oversize
        }
    ));
    assert!(matches!(
        read("inner/").new,
        FileContent::Unshown {
            why: contracts::agent::Unshown::Nested
        }
    ));
}

#[test]
fn cho1b_a_path_that_leaves_the_checkout_is_still_unsafe() {
    let s = shop();
    let (g, edits, groups) = listed(&s, edit);
    for path in ["../tree/docs/a.md", "/etc/passwd", "docs/../keep.txt"] {
        let err = g
            .compare_group_file(&edits, &key_of(&groups[0]), path, CompareTarget::Tree, None)
            .unwrap_err();
        assert!(
            err.message.starts_with("unsafe_path"),
            "{path}: {}",
            err.message
        );
    }
}

#[test]
fn cho1c_a_removed_worktree_answers_worktree_missing_for_the_file_and_leaves_the_list_empty() {
    let s = shop();
    let (g, edits, groups) = listed(&s, edit);
    let key = key_of(&groups[0]);
    std::fs::remove_dir_all(&s.work).unwrap();
    let err = g
        .compare_group_file(&edits, &key, "docs/a.md", CompareTarget::Tree, None)
        .unwrap_err();
    assert!(
        err.message.starts_with("worktree_missing"),
        "{}",
        err.message
    );
    assert!(
        g.owned_groups_since(&s.root, &edits, &s.before.starts)
            .is_empty()
    );
}

#[test]
fn cho1g_a_list_asked_for_during_a_read_shows_what_changed_since() {
    let rt = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    rt.block_on(async {
        let join = std::sync::Arc::new(agents::lane::Join::<&'static str>::default());
        let (moved, wait) = tokio::sync::oneshot::channel::<()>();
        let first = tokio::spawn({
            let join = join.clone();
            async move {
                join.run("a", async {
                    wait.await.unwrap();
                    "before the switch"
                })
                .await
            }
        });
        tokio::task::yield_now().await;
        let second = tokio::spawn({
            let join = join.clone();
            async move { join.run("a", async { "after the switch" }).await }
        });
        tokio::task::yield_now().await;
        moved.send(()).unwrap();
        first.await.unwrap();
        assert_eq!(second.await.unwrap(), "after the switch");
    });
}

fn counted(s: &Shop) -> (Git, PathBuf) {
    let bin = s.root.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let real = String::from_utf8(
        std::process::Command::new("which")
            .arg("git")
            .output()
            .unwrap()
            .stdout,
    )
    .unwrap();
    let log = s.root.join("git.log");
    std::fs::write(
        bin.join("git"),
        format!(
            "#!/bin/sh\necho x >> {}\nexec {} \"$@\"\n",
            log.display(),
            real.trim()
        ),
    )
    .unwrap();
    std::fs::set_permissions(
        bin.join("git"),
        std::os::unix::fs::PermissionsExt::from_mode(0o755),
    )
    .unwrap();
    let path = format!("{}:{}", bin.display(), std::env::var("PATH").unwrap());
    (Git::with_path(path), log)
}

#[test]
fn cho1h_a_file_read_starts_at_most_two_git_processes() {
    for files in [1usize, 30] {
        let s = shop();
        let (_, edits, groups) = listed(&s, |s| {
            for n in 0..files {
                put(&s.work, &format!("docs/new{n}.md"), b"x\n");
            }
            edit(s);
        });
        let (counting, log) = counted(&s);
        let group = &groups[0];
        let read = counting
            .compare_group_file(
                &edits,
                &key_of(group),
                "docs/a.md",
                CompareTarget::Tree,
                None,
            )
            .unwrap();
        assert!(read.status.is_some());
        let runs = std::fs::read_to_string(&log).map_or(0, |text| text.lines().count());
        assert!(runs <= 2, "{files} files: {runs} git processes");
    }
}
