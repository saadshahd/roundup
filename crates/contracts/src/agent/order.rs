use super::{ASK_CAP, Order, TITLE_CAP};
use crate::Error;

impl Order {
    pub fn work(ask: &str) -> Self {
        Self::Work {
            title: None,
            ask: ask.to_owned(),
            done: None,
            limits: Vec::new(),
        }
    }

    pub fn clarification(question: &str) -> Self {
        Self::Clarification {
            question: question.to_owned(),
        }
    }

    pub fn validate(&self) -> Result<(), Error> {
        match self {
            Self::Work {
                title,
                ask,
                done,
                limits,
            } => {
                if ask.trim().is_empty() {
                    return Err(Error::EmptyOrderAsk);
                }
                if title
                    .as_deref()
                    .is_some_and(|title| title.trim().is_empty())
                {
                    return Err(Error::EmptyOrderTitle);
                }
                if done.as_deref().is_some_and(|done| done.trim().is_empty()) {
                    return Err(Error::EmptyOrderDone);
                }
                if limits.iter().any(|limit| limit.trim().is_empty()) {
                    return Err(Error::EmptyOrderLimit);
                }
            }
            Self::Clarification { question } => {
                if question.trim().is_empty() {
                    return Err(Error::EmptyOrderQuestion);
                }
            }
        }
        Ok(())
    }

    pub fn validate_explicit(&self) -> Result<(), Error> {
        self.validate()?;
        if let Self::Work { title, ask, .. } = self {
            let chars = ask.trim().chars().count();
            let words = title
                .as_deref()
                .map_or(0, |title| title.split_whitespace().count());
            match (chars > ASK_CAP, words > TITLE_CAP) {
                (true, true) => return Err(Error::OrderTooLong { chars, words }),
                (true, false) => return Err(Error::OrderAskTooLong(chars)),
                (false, true) => return Err(Error::OrderTitleTooLong(words)),
                (false, false) => {}
            }
        }
        Ok(())
    }
}
