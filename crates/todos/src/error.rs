use rpc::RpcError;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("not found: {0}")]
    NotFound(String),
    #[error("{0}")]
    Forbidden(String),
    #[error("{0}")]
    Conflict(String),
    #[error("{0}")]
    InvalidParams(String),
    #[error("Can't undo: \"{name}\" was removed too. Undo that first.")]
    UndoParent { id: String, name: String },
    #[error("Can't undo: \"{name}\" already occupies the removed item's identity.")]
    UndoIdentity {
        id: String,
        name: String,
        removable: bool,
    },
    #[error("{0}")]
    Sql(#[from] rusqlite::Error),
    #[error("{0}")]
    Codec(#[from] serde_json::Error),
    #[error("{0}")]
    Internal(String),
    #[error(transparent)]
    Rpc(#[from] RpcError),
}

impl Error {
    pub(crate) fn internal(why: impl std::fmt::Display) -> Self {
        Self::Internal(why.to_string())
    }
}

impl From<Error> for RpcError {
    fn from(error: Error) -> Self {
        match error {
            Error::NotFound(what) => Self::not_found(what),
            Error::Forbidden(why) => Self::forbidden(why),
            Error::Conflict(why) => Self::conflict(why),
            Error::InvalidParams(why) => Self::new(rpc::code::INVALID_PARAMS, why),
            Error::UndoParent { id, name } => Self::undo_parent(id, name),
            Error::UndoIdentity {
                id,
                name,
                removable,
            } => Self::undo_identity(id, name, removable),
            Error::Rpc(error) => error,
            error @ (Error::Sql(_) | Error::Codec(_) | Error::Internal(_)) => Self::internal(error),
        }
    }
}
