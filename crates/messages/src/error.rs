use rpc::{RpcError, code};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0}")]
    Internal(String),
    #[error("not found: {0}")]
    NotFound(String),
    #[error("{0}")]
    Forbidden(String),
    #[error("{0}")]
    Conflict(String),
    #[error("{0}")]
    InvalidParams(String),
    #[error("{0}")]
    InboxUnavailable(String),
    #[error("{}", .0.message)]
    Rpc(#[from] RpcError),
}

impl Error {
    pub(crate) fn internal(cause: impl std::fmt::Display) -> Self {
        Self::Internal(cause.to_string())
    }

    pub(crate) fn not_found(what: impl std::fmt::Display) -> Self {
        Self::NotFound(what.to_string())
    }

    pub(crate) fn forbidden(message: impl Into<String>) -> Self {
        Self::Forbidden(message.into())
    }

    pub(crate) fn conflict(message: impl Into<String>) -> Self {
        Self::Conflict(message.into())
    }

    pub(crate) fn invalid_params(message: impl Into<String>) -> Self {
        Self::InvalidParams(message.into())
    }

    pub(crate) fn inbox_unavailable(message: impl Into<String>) -> Self {
        Self::InboxUnavailable(message.into())
    }
}

impl From<Error> for RpcError {
    fn from(err: Error) -> Self {
        match err {
            Error::Rpc(err) => err,
            Error::NotFound(what) => RpcError::not_found(what),
            Error::Forbidden(message) => RpcError::forbidden(message),
            Error::Conflict(message) => RpcError::conflict(message),
            Error::InvalidParams(message) => RpcError::new(code::INVALID_PARAMS, message),
            Error::InboxUnavailable(message) => RpcError::new(code::INBOX_UNAVAILABLE, message),
            Error::Internal(message) => RpcError::internal(message),
        }
    }
}
