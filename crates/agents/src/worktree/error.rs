use rpc::{RpcError, code};

pub(crate) const MISSING_REFUSAL: &str = "worktree_missing";

#[derive(Debug, thiserror::Error)]
pub(crate) enum WorktreeError {
    #[error("worktree_missing: {0}")]
    Missing(String),
    #[error("worktree_gone: {0}")]
    Gone(String),
    #[error("worktree_dirty: the Worktree has changes")]
    Dirty,
    #[error("worktree_failed: {0}")]
    Failed(String),
    #[error("remote_unreachable: {0}")]
    RemoteUnreachable(String),
}

impl From<WorktreeError> for RpcError {
    fn from(err: WorktreeError) -> Self {
        let message = err.to_string();
        match err {
            WorktreeError::Missing(_) | WorktreeError::Gone(_) => {
                RpcError::new(code::NOT_FOUND, message)
            }
            WorktreeError::Failed(_) | WorktreeError::RemoteUnreachable(_) => {
                RpcError::internal(message)
            }
            WorktreeError::Dirty => RpcError::conflict(message),
        }
    }
}
