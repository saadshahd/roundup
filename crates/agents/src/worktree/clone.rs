//! MC88: an Agent on a Machine other than its Project folder's works in a clone of the folder's
//! `origin` that roundup keeps on that Machine, under `~/.roundup/clones/`.

use std::path::Path;

use rpc::RpcError;

use super::location::folder_key;
use super::{Git, Provision, WorktreeLocation, failed, invalid};

impl Git {
    /// MC88: plan `id`'s Worktree in the clone of `project`'s `origin` on `machine` (`None` for
    /// this Mac), cloned there first or fetched, starting from the Base commit as `project` holds
    /// it. `self` runs where `project` is; nothing is pushed and `project` is only read.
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
            .join(folder_key(project));
        there.clone_or_fetch(&url, &clone)?;
        there
            .run(&clone, &["cat-file", "-e", &format!("{commit}^{{commit}}")])
            .map_err(|_| invalid("base_not_on_origin", &commit))?;
        let mut plan = there.plan_on(&clone, id, branch)?;
        plan.worktree.base = base;
        if !plan.keeps_branch() {
            plan.commit = commit;
        }
        plan.worktree.location = Some(WorktreeLocation {
            machine,
            repo: clone.to_string_lossy().into_owned(),
        });
        Ok(plan)
    }

    /// `git fetch origin` in the clone at `clone`, or `git clone <url>` into it when it holds no
    /// repository yet; a failed clone leaves no folder a later start would take as whole.
    fn clone_or_fetch(&self, url: &str, clone: &Path) -> Result<(), RpcError> {
        if self.is_dir(&clone.join(".git")) {
            return self
                .run(clone, &["fetch", "origin"])
                .map(drop)
                .map_err(failed);
        }
        let path = clone.to_string_lossy();
        self.run(Path::new("/"), &["clone", url, &path])
            .map(drop)
            .map_err(|err| match self.remove_folder(clone) {
                Ok(()) => failed(err),
                Err(left) => failed(format!("{err}; the partial clone stays: {left}")),
            })
    }
}
