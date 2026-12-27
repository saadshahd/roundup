use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::conn::{GENERATION, MIN_CORE};

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
pub struct RpcError {
    pub code: i64,
    pub message: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub hint: String,
}

impl RpcError {
    pub(crate) fn from_value(v: &Value) -> RpcError {
        let text = |p: &str| {
            v.get("data")
                .and_then(|d| d.get(p))
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned()
        };
        RpcError {
            code: v.get("code").and_then(Value::as_i64).unwrap_or_default(),
            message: v
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
            kind: text("kind"),
            hint: text("hint"),
        }
    }
}

impl std::fmt::Display for RpcError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{} ({}, {}): {}",
            self.message, self.code, self.kind, self.hint
        )
    }
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("herdr-core is missing")]
    Missing,
    #[error("herdr-core refused protocol generation {GENERATION}: {0}")]
    Refused(RpcError),
    #[error(
        "herdr-core {0} is older than {MIN_CORE}, the oldest this build runs on; update herdr-core"
    )]
    TooOld(String),
    #[error("herdr-core lists no {0}; update herdr-core")]
    NoMethod(String),
    #[error("{0}")]
    Update(String),
    #[error("{0}")]
    Install(String),
    #[error("herdr-core is not on the ssh PATH")]
    NotOnPath,
    #[error("connection to herdr-core closed")]
    Closed,
    #[error("herdr-core did not answer")]
    TimedOut,
    #[error("herdr-core error: {0}")]
    Rpc(RpcError),
    #[error("herdr-core protocol error: {0}")]
    Protocol(String),
    #[error("herdr-core's socket {0}: {1}")]
    Socket(String, std::io::Error),
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
}

impl Error {
    pub fn code(&self) -> &'static str {
        match self {
            Error::Missing => "core_missing",
            Error::Refused(_) => "unsupported_generation",
            Error::TooOld(_) => "core_too_old",
            Error::NoMethod(_) => "core_no_method",
            Error::Update(_) => "update_failed",
            Error::Install(_) => "install_failed",
            Error::NotOnPath => "not_on_path",
            Error::Closed => "core_closed",
            Error::TimedOut => "core_silent",
            Error::Rpc(_) => "core_error",
            Error::Protocol(_) => "core_protocol",
            Error::Io(_) | Error::Socket(..) => "core_io",
        }
    }
}

impl Error {
    pub fn kind(&self) -> String {
        match self {
            Error::Rpc(e) if !e.kind.is_empty() => e.kind.clone(),
            Error::Rpc(e) if e.code == -32602 => "invalid_params".to_owned(),
            Error::Update(kind) => kind.clone(),
            other => other.code().to_owned(),
        }
    }
}

pub type Result<T> = std::result::Result<T, Error>;
