use std::path::{Path, PathBuf};
use std::process::Command;

fn git(dir: &Path, args: &[&str]) -> Option<String> {
    let out = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .output()
        .ok()
        .filter(|out| out.status.success())?;
    Some(String::from_utf8(out.stdout).ok()?.trim().to_owned())
}

pub fn stamp(dir: &Path, digits: u8) -> String {
    git(dir, &["rev-parse", &format!("--short={digits}"), "HEAD"]).unwrap_or_default()
}

fn git_path(dir: &Path, name: &str) -> Option<PathBuf> {
    let path = PathBuf::from(git(dir, &["rev-parse", "--git-path", name])?);
    Some(if path.is_absolute() {
        path
    } else {
        dir.join(path)
    })
}

pub fn rerun_paths(dir: &Path) -> Vec<PathBuf> {
    let mut paths: Vec<PathBuf> = git_path(dir, "HEAD").into_iter().collect();
    if paths.is_empty() {
        return paths;
    }
    if let Some(head_ref) = git(dir, &["symbolic-ref", "-q", "HEAD"])
        && let Some(loose) = git_path(dir, &head_ref)
    {
        paths.extend(
            loose
                .ancestors()
                .find(|path| path.exists())
                .map(Path::to_path_buf),
        );
    }
    paths.extend(git_path(dir, "packed-refs").filter(|path| path.exists()));
    paths
}
