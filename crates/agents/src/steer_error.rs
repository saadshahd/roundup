use super::*;

#[derive(Debug)]
pub(super) enum SteerError {
    Refused(PromptError),
    Uncertain(PromptError),
}

impl std::fmt::Display for SteerError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Refused(err) | Self::Uncertain(err) => err.fmt(f),
        }
    }
}

impl From<SteerError> for PromptError {
    fn from(error: SteerError) -> Self {
        match error {
            SteerError::Refused(err) | SteerError::Uncertain(err) => err,
        }
    }
}
