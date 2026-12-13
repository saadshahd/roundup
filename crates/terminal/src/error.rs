use rpc::RpcError;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0}")]
    Internal(String),
    #[error("{0} poisoned")]
    Poisoned(&'static str),
    #[error("not found: {0}")]
    NotFound(String),
    #[error("{0}")]
    Conflict(String),
    #[error("{0}")]
    InvalidParams(String),
    #[error("{0}")]
    UnknownOutcome(String),
    #[error(transparent)]
    Rpc(#[from] RpcError),
}

const MISSING_CORE: &str = "herdr-core is not installed. Install it with: curl -fsSL https://releases.herdr.dev/core/install.sh | sh";

const REGISTRY_UNSAVED: &str = "cannot save terminals";

impl Error {
    pub(crate) fn internal(err: impl std::fmt::Display) -> Self {
        Self::Internal(err.to_string())
    }

    pub(crate) fn core(err: &herdr::Error) -> Self {
        if matches!(err, herdr::Error::Missing) {
            return Self::Internal(format!("{}: {MISSING_CORE}", err.code()));
        }
        let text = err.to_string();
        let code = if text.contains(REGISTRY_UNSAVED) {
            "registry_unsaved"
        } else {
            err.code()
        };
        Self::Internal(format!("{code}: {err}"))
    }

    pub(crate) fn not_found(what: impl std::fmt::Display) -> Self {
        Self::NotFound(what.to_string())
    }

    pub(crate) fn is_not_found(&self) -> bool {
        match self {
            Self::NotFound(_) => true,
            Self::Rpc(err) => err.code == rpc::code::NOT_FOUND,
            _ => false,
        }
    }

    pub(crate) fn conflict(message: impl Into<String>) -> Self {
        Self::Conflict(message.into())
    }

    pub(crate) fn unknown_outcome(message: impl Into<String>) -> Self {
        Self::UnknownOutcome(message.into())
    }
}

pub(crate) trait Locked<T> {
    fn locked(&self, what: &'static str) -> Result<std::sync::MutexGuard<'_, T>, Error>;
}

impl<T> Locked<T> for std::sync::Mutex<T> {
    fn locked(&self, what: &'static str) -> Result<std::sync::MutexGuard<'_, T>, Error> {
        self.lock().map_err(|_| Error::Poisoned(what))
    }
}

impl From<Error> for RpcError {
    fn from(err: Error) -> Self {
        match err {
            Error::Internal(message) => RpcError::internal(message),
            Error::Poisoned(what) => RpcError::internal(format!("{what} poisoned")),
            Error::NotFound(what) => RpcError::not_found(what),
            Error::Conflict(message) => RpcError::conflict(message),
            Error::InvalidParams(message) => RpcError::new(rpc::code::INVALID_PARAMS, message),
            Error::UnknownOutcome(message) => RpcError::unknown_outcome(message),
            Error::Rpc(err) => err,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{code}: {message}")]
pub struct FileError {
    pub code: String,
    pub message: String,
}

impl FileError {
    pub(crate) fn core(err: herdr::Error) -> Self {
        match err {
            herdr::Error::Rpc(rpc) => Self {
                code: rpc.kind.clone(),
                message: rpc.to_string(),
            },
            other => Self {
                code: other.code().to_owned(),
                message: other.to_string(),
            },
        }
    }
}

impl From<Error> for FileError {
    fn from(err: Error) -> Self {
        Self {
            code: "core_unreachable".into(),
            message: err.to_string(),
        }
    }
}
