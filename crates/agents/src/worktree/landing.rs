//! G4: Landing, the one way a Worktree's branch reaches its Base.

use std::path::Path;
use std::process::Stdio;

use rpc::RpcError;

use super::{Git, Worktree, WorktreeError, failed, remote};

const CHECK_SCRIPT: &str = "exec 2>&1; eval \"$1\"; s=$?; [ $s = 127 ] && printf '\\n\\001searched PATH=%s\\n' \"$PATH\"; exit $s";
const PATH_MARK: &str = "\u{1}searched PATH=";

fn missing_program(text: &str) -> Option<String> {
    let (body, path) = text.rsplit_once(PATH_MARK)?;
    let line = body.lines().find(|l| l.contains("not found"))?;
    let program = match line.split_once("command not found: ") {
        Some((_, program)) => program,
        None => line
            .split_once(": command not found")
            .or_else(|| line.split_once(": not found"))?
            .0
            .rsplit(": ")
            .next()?,
    };
    Some(format!(
        "{}: command not found; searched PATH={}",
        program.trim(),
        path.trim()
    ))
}

impl Git {
    #[must_use]
    pub fn with_shell(mut self, shell: impl Into<std::ffi::OsString>) -> Self {
        self.shell = Some(shell.into());
        self
    }

    /// G4: rebase the branch onto the Base, run `check` in the Worktree, fast-forward the Base.
    /// Every failure leaves the branch, the Worktree and the Base as they were. The checks run in
    /// the order the scenario lists, so one code wins when several hold.
    pub fn land(
        &self,
        project: &Path,
        worktree: &Worktree,
        check: Option<&str>,
    ) -> Result<String, RpcError> {
        if worktree.location.is_some() {
            return Err(RpcError::new(
                rpc::code::INVALID_PARAMS,
                "land_from_clone: this Agent works in a clone on another Machine; its own git push carries its work",
            ));
        }
        if !self.is_dir(&worktree.path) {
            return Err(WorktreeError::Missing(worktree.path.display().to_string()).into());
        }
        let Some(check) = check else {
            return Err(RpcError::conflict(
                "check_missing: the Project has no check; set one with project.setWorktrees",
            ));
        };
        if self.dirty(worktree)? {
            return Err(WorktreeError::Dirty.into());
        }
        let base_ref = format!("refs/heads/{}", worktree.base);
        let moved =
            || RpcError::conflict(format!("base_moved: {} is not checked out", worktree.base));
        let checked_out = self.run(project, &["symbolic-ref", "HEAD"]).ok();
        if checked_out.as_deref() != Some(&base_ref)
            || self.reference(project, &base_ref)?.is_none()
        {
            return Err(moved());
        }
        let before = self
            .run(&worktree.path, &["rev-parse", "HEAD"])
            .map_err(failed)?;
        let undo =
            |err: RpcError| match self.run(&worktree.path, &["reset", "--hard", "-q", &before]) {
                Ok(_) => {
                    let _ = self.run(&worktree.path, &["clean", "-fdq"]);
                    err
                }
                Err(reset) => failed(format!("{err}; could not restore the branch: {reset}")),
            };

        if let Err(err) = self.run(&worktree.path, &["rebase", &base_ref]) {
            let paths = self
                .run(&worktree.path, &["diff", "--name-only", "--diff-filter=U"])
                .unwrap_or_default();
            self.run(&worktree.path, &["rebase", "--abort"])
                .map_err(|abort| failed(format!("could not abort the rebase: {abort}")))?;
            return Err(if paths.is_empty() {
                failed(err)
            } else {
                RpcError::conflict(format!(
                    "landing_conflict: {}",
                    paths.lines().collect::<Vec<_>>().join(", ")
                ))
            });
        }

        let output = match self.remote().map_err(|err| undo(failed(err)))? {
            Some(machine) => {
                let command = remote::argv(["sh", "-c", CHECK_SCRIPT, "sh", check]);
                self.exec_on(&machine, &worktree.path, &command, remote::CHECK_LIMIT)
            }
            None => {
                let mut command = rpc::busy::command("sh");
                if let Some(path) = self.shell.as_deref().and_then(login_path) {
                    command.env("PATH", path);
                }
                command
                    .current_dir(&worktree.path)
                    .args(["-c", CHECK_SCRIPT, "sh", check])
                    .stdin(Stdio::null())
                    .output()
                    .map_err(|err| err.to_string())
            }
        }
        .map_err(|err| undo(failed(err)))?;
        if !output.status.success() {
            let text = String::from_utf8_lossy(&output.stdout);
            if let Some(missing) = missing_program(&text) {
                return Err(undo(RpcError::conflict(format!("check_failed: {missing}"))));
            }
            let lines: Vec<&str> = text.lines().collect();
            let skip = lines.len().saturating_sub(20);
            let tail = lines
                .iter()
                .skip(skip)
                .copied()
                .collect::<Vec<_>>()
                .join("\n");
            return Err(undo(RpcError::conflict(format!("check_failed: {tail}"))));
        }
        if self.dirty(worktree).map_err(undo)? {
            return Err(undo(RpcError::conflict("check_failed: check left changes")));
        }

        let touched = self
            .run(
                project,
                &["diff", "--name-only", "-z", &base_ref, &worktree.branch],
            )
            .map_err(|err| undo(failed(err)))?;
        let touched: Vec<&str> = touched.split('\0').filter(|p| !p.is_empty()).collect();
        let status = self
            .run(
                project,
                &[
                    "--no-optional-locks",
                    "status",
                    "--porcelain",
                    "-z",
                    "--untracked-files=all",
                ],
            )
            .map_err(|err| undo(failed(err)))?;
        let mut entries = status.split('\0').filter(|e| !e.is_empty());
        while let Some(entry) = entries.next() {
            let path = entry.get(3..).unwrap_or_default();
            if matches!(entry.get(..1), Some("R" | "C")) {
                entries.next();
            }
            if touched.contains(&path) {
                return Err(undo(RpcError::conflict(format!(
                    "base_dirty: {path} has changes in the Project folder"
                ))));
            }
        }
        if self
            .run(project, &["merge", "--ff-only", "-q", &worktree.branch])
            .is_err()
        {
            return Err(undo(moved()));
        }
        self.run(project, &["rev-parse", &base_ref]).map_err(failed)
    }
}

fn login_path(shell: &std::ffi::OsStr) -> Option<std::ffi::OsString> {
    let output = rpc::busy::command(shell)
        .args(["-l", "-c", "printenv PATH"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let line = text.lines().rev().find(|l| !l.trim().is_empty())?;
    Some(line.trim().into())
}
