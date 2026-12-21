use crate::agent::{ASK_CAP, TITLE_CAP};

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum Error {
    #[error("order ask must not be empty")]
    EmptyOrderAsk,
    #[error("order title must not be empty")]
    EmptyOrderTitle,
    #[error("order done must not be empty")]
    EmptyOrderDone,
    #[error("order limits must not be empty")]
    EmptyOrderLimit,
    #[error("order question must not be empty")]
    EmptyOrderQuestion,
    #[error("order ask is {0} characters, max {ASK_CAP}")]
    OrderAskTooLong(usize),
    #[error("order title is {0} words, max {TITLE_CAP}")]
    OrderTitleTooLong(usize),
    #[error(
        "order ask is {chars} characters, max {ASK_CAP}; order title is {words} words, max {TITLE_CAP}"
    )]
    OrderTooLong { chars: usize, words: usize },
    #[error("an owner selector must be resolved by the Daemon")]
    UnresolvedOwner,
    #[error("must not be empty")]
    TextEmpty,
    #[error("must be at most {0} bytes")]
    TextTooLong(usize),
    #[error("invalid ordinal {0:?}")]
    InvalidOrdinal(String),
    #[error("{name}: fill {field}")]
    IncompleteMetadata {
        name: &'static str,
        field: &'static str,
    },
}

impl From<Error> for String {
    fn from(error: Error) -> String {
        error.to_string()
    }
}
