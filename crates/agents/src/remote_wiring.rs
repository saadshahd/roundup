use super::*;
use crate::worktree::WorktreeError;

impl Agents {
    fn repo_of(&self, id: &str) -> Result<(worktree::Git, std::path::PathBuf), RpcError> {
        Ok(match self.shared.worktree_of(id)? {
            Some(w) => {
                let (git, _) = self.shared.git.at(w.location.as_ref(), self.project_dir());
                (git, w.path)
            }
            None => (self.shared.git.clone(), self.project_dir().to_owned()),
        })
    }

    #[expect(clippy::disallowed_methods, reason = "LN11662 exception")]
    pub(super) async fn remote_main(
        &self,
        id: &str,
    ) -> Result<contracts::agent::RemoteMain, RpcError> {
        let (git, repo) = self.repo_of(id)?;
        tokio::task::spawn_blocking(move || git.remote_main(&repo))
            .await
            .map_err(|err| RpcError::from(WorktreeError::Failed(err.to_string())))?
    }

    #[expect(clippy::disallowed_methods, reason = "LN11662 exception")]
    pub(super) async fn fetch_remote_main(
        &self,
        id: &str,
    ) -> Result<contracts::agent::FetchedMain, RpcError> {
        let (git, repo) = self.repo_of(id)?;
        tokio::task::spawn_blocking(move || git.fetch_remote_main(&repo))
            .await
            .map_err(|err| RpcError::from(WorktreeError::Failed(err.to_string())))?
    }
}
