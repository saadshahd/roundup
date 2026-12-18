#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

use agents::worktree::Git;
use contracts::agent::CompareTarget;

const RUNS: usize = 20;
const FILES: usize = 200;

fn git(dir: &Path, args: &[&str]) {
    let status = Command::new("git")
        .args(["-c", "user.name=t", "-c", "user.email=t@t"])
        .args(args)
        .current_dir(dir)
        .status()
        .unwrap();
    assert!(status.success(), "git {args:?}");
}

fn p95(times: &mut [Duration]) -> Duration {
    times.sort();
    times[(times.len() * 95).div_ceil(100) - 1]
}

#[test]
#[ignore = "a measurement: prints the times for Issue #8545"]
fn u8545c_the_changes_calls_answer_under_a_second() {
    let root = tempfile::tempdir().unwrap();
    let origin = root.path().join("origin.git");
    let work = root.path().join("work");
    std::fs::create_dir_all(&origin).unwrap();
    git(&origin, &["init", "--bare", "-b", "main"]);
    git(root.path(), &["clone", origin.to_str().unwrap(), "work"]);
    for index in 0..FILES {
        std::fs::write(work.join(format!("f{index}.txt")), "one\ntwo\n").unwrap();
    }
    git(&work, &["add", "."]);
    git(&work, &["commit", "-m", "base"]);
    git(&work, &["push", "origin", "HEAD:main"]);
    git(&work, &["fetch", "origin"]);
    for index in 0..FILES {
        std::fs::write(work.join(format!("f{index}.txt")), "one\nthree\n").unwrap();
    }

    let worktree = agents::worktree::Worktree {
        path: work.clone(),
        branch: "main".into(),
        base: "main".into(),
        adopted: true,
        agent: None,
        location: None,
    };
    let engine = Git::from_env();
    let (mut listing, mut compare) = (Vec::new(), Vec::new());
    for _ in 0..RUNS {
        let start = Instant::now();
        let files = engine
            .changed_files(&worktree, CompareTarget::Tree)
            .unwrap();
        listing.push(start.elapsed());
        assert_eq!(files.files.len(), FILES);

        let start = Instant::now();
        engine
            .compare_file(&work, "f0.txt", CompareTarget::Tree)
            .unwrap();
        compare.push(start.elapsed());
    }
    let (listing_p95, compare_p95) = (p95(&mut listing), p95(&mut compare));
    println!(
        "changed_files: p95 {listing_p95:?}, max {:?}",
        listing.last().unwrap()
    );
    println!(
        "compare_file: p95 {compare_p95:?}, max {:?}",
        compare.last().unwrap()
    );
    assert!(listing_p95 < Duration::from_secs(1));
}
