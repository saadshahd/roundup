use std::path::Path;

use rpc::RpcError;

use super::location::path_key;
use super::{Git, Provision, Worktree, WorktreeLocation, failed, invalid};

pub struct Carry {
    before: String,
    on_origin: Option<String>,
    pushed: bool,
}

impl Git {
    pub fn plan_in_clone(
        &self,
        project: &Path,
        machine: Option<String>,
        id: &str,
        branch: Option<&str>,
    ) -> Result<Provision, RpcError> {
        let url = self
            .run(project, &["remote", "get-url", "origin"])
            .map_err(|_| invalid("no_origin", format!("{} has no origin", project.display())))?;
        let (commit, base) = self.base_head(project)?;
        let there = self.on(machine.clone());
        let clone = there
            .home()
            .map_err(failed)?
            .join(".roundup")
            .join("clones")
            .join(path_key(project));
        there.clone_or_fetch(&url, &clone)?;
        there
            .run(&clone, &["cat-file", "-e", &format!("{commit}^{{commit}}")])
            .map_err(|_| invalid("base_not_on_origin", &commit))?;
        there
            .run(
                &clone,
                &["update-ref", &format!("refs/heads/{base}"), &commit],
            )
            .map_err(failed)?;
        let mut plan = there.plan_on(&clone, id, branch)?;
        let pushed = branch.and_then(|b| there.read(&clone, &format!("refs/remotes/origin/{b}")));
        plan.worktree.base = base;
        if !plan.keeps_branch() && pushed.is_none() {
            plan.commit = commit;
        }
        plan.worktree.location = Some(WorktreeLocation {
            machine,
            repo: clone.to_string_lossy().into_owned(),
        });
        Ok(plan)
    }

    pub fn plan_moved(
        &self,
        project: &Path,
        to: Option<String>,
        id: &str,
        branch: &str,
    ) -> Result<Provision, RpcError> {
        if *self.machine.read().unwrap_or_else(|e| e.into_inner()) != to {
            return self.plan_in_clone(project, to, id, Some(branch));
        }
        self.fetch_tracking(
            project,
            "origin",
            &[&format!("refs/heads/{branch}")],
            &[],
            None,
        )
        .map_err(failed)?;
        self.plan_on(project, id, Some(branch))
    }

    pub fn carry(&self, worktree: &Worktree, title: &str) -> Result<Carry, RpcError> {
        let path = &worktree.path;
        let remote = format!("refs/heads/{}", worktree.branch);
        let on_origin = self
            .run(path, &["ls-remote", "origin", &remote])
            .map_err(|err| invalid("push_failed", err))?
            .split_whitespace()
            .next()
            .map(str::to_owned);
        let before = self.run(path, &["rev-parse", "HEAD"]).map_err(failed)?;
        let mut carry = Carry {
            before,
            on_origin,
            pushed: false,
        };
        if !self
            .run_raw(path, &["status", "--porcelain"])
            .map_err(failed)?
            .is_empty()
        {
            self.run(path, &["add", "-A"]).map_err(failed)?;
            if let Err(err) = self.run(path, &["commit", "-q", "-m", title]) {
                let unstaged = self.run(path, &["reset", "-q"]).err();
                return Err(invalid(
                    "commit_failed",
                    unstaged.map_or(err.clone(), |left| format!("{err}; {left}")),
                ));
            }
        }
        let to = format!("HEAD:{remote}");
        if let Err(err) = self.run(path, &["push", "-q", "origin", &to]) {
            self.uncarry(worktree, &carry);
            return Err(invalid("push_failed", err));
        }
        carry.pushed = true;
        Ok(carry)
    }

    pub fn uncarry(&self, worktree: &Worktree, carry: &Carry) {
        let path = &worktree.path;
        let remote = format!("refs/heads/{}", worktree.branch);
        if carry.pushed {
            let undone = match &carry.on_origin {
                None => self.run(path, &["push", "-q", "origin", "--delete", &remote]),
                Some(old) => self.run(
                    path,
                    &[
                        "push",
                        "-q",
                        "--force",
                        "origin",
                        &format!("{old}:{remote}"),
                    ],
                ),
            };
            if let Err(err) = undone {
                log::warn!("agents: could not restore origin's branch: {err}");
            }
        }
        if let Err(err) = self.run(path, &["reset", "-q", &carry.before]) {
            log::warn!("agents: could not restore the Worktree's edits: {err}");
        }
    }

    fn clone_or_fetch(&self, url: &str, clone: &Path) -> Result<(), RpcError> {
        if self.is_dir(&clone.join(".git")) {
            return self
                .fetch_tracking(clone, "origin", &["refs/heads/*"], &[], None)
                .map_err(failed);
        }
        let path = clone.to_string_lossy();
        self.run(Path::new("/"), &["clone", url, &path])
            .map(drop)
            .map_err(|err| match self.remove_dir(clone) {
                Ok(()) => failed(err),
                Err(left) => failed(format!("{err}; the partial clone stays: {left}")),
            })
    }
}
