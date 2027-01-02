use rpc::RpcError;

#[derive(Debug, thiserror::Error)]
pub(crate) enum StoreError {
    #[error(transparent)]
    Sql(#[from] rusqlite::Error),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    #[error(transparent)]
    Ordinal(#[from] std::num::ParseIntError),
    #[error(transparent)]
    Range(#[from] std::num::TryFromIntError),
    #[error("not found: {0}")]
    NotFound(String),
    #[error("{0}")]
    Conflict(String),
    #[error("{0}")]
    Forbidden(String),
    #[error("{0}")]
    Invalid(String),
    #[error("{0}")]
    Internal(String),
    #[error(transparent)]
    Refused(#[from] RpcError),
}

impl StoreError {
    pub(crate) fn busy(&self) -> bool {
        matches!(self, Self::Sql(err)
            if err.sqlite_error_code() == Some(rusqlite::ErrorCode::DatabaseBusy))
    }

    pub(crate) fn passes(&self) -> bool {
        use rusqlite::ErrorCode::*;
        matches!(self, Self::Sql(err) if matches!(
            err.sqlite_error_code(),
            Some(DatabaseBusy | DatabaseLocked | DiskFull | SystemIoFailure | CannotOpen)
        ))
    }

    pub(crate) fn not_found(what: impl std::fmt::Display) -> Self {
        Self::NotFound(what.to_string())
    }

    pub(crate) fn conflict(message: impl Into<String>) -> Self {
        Self::Conflict(message.into())
    }

    pub(crate) fn forbidden(message: impl Into<String>) -> Self {
        Self::Forbidden(message.into())
    }

    pub(crate) fn invalid(message: impl Into<String>) -> Self {
        Self::Invalid(message.into())
    }

    pub(crate) fn internal(message: impl std::fmt::Display) -> Self {
        Self::Internal(message.to_string())
    }
}

impl From<StoreError> for RpcError {
    fn from(error: StoreError) -> Self {
        match error {
            StoreError::Sql(_)
            | StoreError::Json(_)
            | StoreError::Ordinal(_)
            | StoreError::Range(_)
            | StoreError::Internal(_) => RpcError::internal(error),
            StoreError::NotFound(what) => RpcError::not_found(what),
            StoreError::Conflict(message) => RpcError::conflict(message),
            StoreError::Forbidden(message) => RpcError::forbidden(message),
            StoreError::Invalid(message) => RpcError::new(rpc::code::INVALID_PARAMS, message),
            StoreError::Refused(error) => error,
        }
    }
}
