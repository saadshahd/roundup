use super::*;
use crate::worktree::WorktreeError;

impl Agents {
    /// The Agent's repository and its runner: its own Worktree's folder where that Worktree was
    /// made, else the Project's (U7693).
    fn repo_of(&self, id: &str) -> Result<(worktree::Git, std::path::PathBuf), RpcError> {
        Ok(match self.shared.worktree_of(id)? {
            Some(w) => {
                let (git, _) = self.shared.git.at(w.location.as_ref(), self.project_dir());
                (git, w.path)
            }
            None => (self.shared.git.clone(), self.project_dir().to_owned()),
        })
    }

    /// U7693a: one `ls-remote`, off the async runtime.
    pub(super) async fn remote_main(
        &self,
        id: &str,
    ) -> Result<contracts::agent::RemoteMain, RpcError> {
        let (git, repo) = self.repo_of(id)?;
        tokio::task::spawn_blocking(move || git.remote_main(&repo))
            .await
            .map_err(|err| RpcError::from(WorktreeError::Failed(err.to_string())))?
    }

    /// U7693b: fetch the remote's main alone, off the async runtime.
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
