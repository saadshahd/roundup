use std::path::Path;

use super::Git;

pub(super) fn exclude_worktrees(git: &Git, exclude: &Path) -> std::io::Result<()> {
    let existing = match git.read_file(exclude) {
        Ok(text) => text,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(err) => return Err(err),
    };
    if existing.lines().any(|line| line.trim() == ".roundup/") {
        return Ok(());
    }
    let mut text = existing;
    if !text.is_empty() && !text.ends_with('\n') {
        text.push('\n');
    }
    text.push_str(".roundup/\n");
    git.write_file(exclude, text.as_bytes())
}
