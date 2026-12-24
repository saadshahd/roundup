use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

fn git(dir: &Path, args: &[&str]) {
    let ok = std::process::Command::new("git")
        .current_dir(dir)
        .args(["-c", "user.name=t", "-c", "user.email=t@t"])
        .args(args)
        .status()
        .unwrap()
        .success();
    assert!(ok, "git {args:?}");
}

fn git_out(dir: &Path, args: &[&str]) -> String {
    let out = std::process::Command::new("git")
        .current_dir(dir)
        .args(args)
        .output()
        .unwrap();
    assert!(out.status.success(), "git {args:?}");
    String::from_utf8(out.stdout).unwrap()
}

/// A commit the Base lacks, a staged edit, an unstaged edit and a new file.
pub fn unsaved_work(folder: &Path) {
    std::fs::write(folder.join("kept.txt"), "one").unwrap();
    git(folder, &["add", "kept.txt"]);
    git(folder, &["commit", "-q", "-m", "ahead"]);
    std::fs::write(folder.join("kept.txt"), "unstaged edit").unwrap();
    std::fs::write(folder.join("staged.txt"), "staged").unwrap();
    git(folder, &["add", "staged.txt"]);
    std::fs::write(folder.join("fresh.txt"), "new file").unwrap();
}

pub fn picture(folder: &Path) -> (String, String, Vec<String>) {
    let bytes = ["kept.txt", "staged.txt", "fresh.txt"]
        .map(|name| std::fs::read_to_string(folder.join(name)).unwrap())
        .to_vec();
    (
        git_out(folder, &["status", "--porcelain"]),
        git_out(folder, &["log", "--format=%s", "main..HEAD"]),
        bytes,
    )
}

pub async fn wait_gone(paths: &[PathBuf], within: Duration) {
    let started = Instant::now();
    let mut tick = tokio::time::interval(Duration::from_millis(50));
    while paths.iter().any(|p| p.exists()) {
        assert!(started.elapsed() < within, "{paths:?} still there");
        tick.tick().await;
    }
}
