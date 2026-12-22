use std::path::PathBuf;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("cannot read Brief {}: {source}", path.display())]
    BriefUnreadable {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("cannot read start Context: {0}")]
    StartContextMalformed(#[from] serde_json::Error),
    #[error("start Context has no additionalContext")]
    StartContextEmpty,
    #[error("cannot read the process table: {0}")]
    ProcessTableUnreadable(std::io::Error),
    #[error("the process scan stopped: {0}")]
    ProcessScanStopped(#[from] tokio::task::JoinError),
}
