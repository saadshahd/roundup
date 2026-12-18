use super::*;
use crate::worktree::WorktreeError;

impl Agents {
    /// HU8: the Worktree on `branch` for `id`, whatever the Project's `worktrees` setting. A
    /// Worktree an Agent already holds on `branch` is the node's too, and comes back with no
    /// `made` value, so a failed start discards nothing that is shared.
    pub(super) async fn provision_branch(
        &self,
        id: &str,
        cwd: &Path,
        branch: &str,
    ) -> Result<(PathBuf, Option<worktree::Worktree>), RpcError> {
        self.shared
            .rail()
            .closed_recovery_ready(Some(crate::rail::agent_id(id)?))?;
        let existing = self
            .shared
            .rail()
            .tree()?
            .into_iter()
            .filter_map(|node| Some((node.worktree()?, node.id.clone())))
            .find(|(existing, _)| existing.branch == branch);
        if let Some((existing, holder)) = existing {
            let location = self
                .shared
                .rail()
                .worktree_location(crate::rail::agent_id(&holder)?)?;
            let (git, _) = self.shared.git.at(location.as_ref(), self.project_dir());
            if !git.is_dir(Path::new(&existing.path)) {
                return Err(WorktreeError::Missing(existing.path).into());
            }
            self.shared.rail().set_worktree(
                crate::rail::agent_id(id)?,
                &existing,
                location.as_ref(),
            )?;
            return Ok((PathBuf::from(existing.path), None));
        }
        let (mapped, made) = self.provision_on(id, cwd, Some(branch)).await?;
        Ok((mapped, Some(made)))
    }
}
