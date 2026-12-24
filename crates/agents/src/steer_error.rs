use super::*;

#[derive(Debug)]
pub(super) enum SteerError {
    Refused(PromptError),
    Uncertain(Typed),
}

#[derive(Clone, Debug)]
pub(super) struct Typed {
    pub(super) id: String,
    pub(super) name: String,
    pub(super) screen: Vec<String>,
}

impl From<Typed> for PromptError {
    fn from(Typed { id, name, screen }: Typed) -> Self {
        Self::NotAccepted {
            id,
            name,
            typed: true,
            screen,
        }
    }
}

impl std::fmt::Display for SteerError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Refused(err) => err.fmt(f),
            Self::Uncertain(typed) => PromptError::from(typed.clone()).fmt(f),
        }
    }
}

impl From<SteerError> for PromptError {
    fn from(error: SteerError) -> Self {
        match error {
            SteerError::Refused(err) => err,
            SteerError::Uncertain(typed) => typed.into(),
        }
    }
}
