use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use specta::Type;
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase")]
#[schemars(description = "ED4: one typed question of a `decide` frame.")]
pub enum Question {
    Choice {
        id: String,
        ask: String,
        options: Vec<String>,
    },
    Score {
        id: String,
        ask: String,
    },
    YesNo {
        id: String,
        ask: String,
    },
}

impl Question {
    #[must_use]
    pub fn id(&self) -> &str {
        match self {
            Self::Choice { id, .. } | Self::Score { id, .. } | Self::YesNo { id, .. } => id,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
#[schemars(
    description = "ED4: one answer of a `decided` frame, typed to its question; `confidence` is between 0 and 1."
)]
pub enum Answer {
    Choice {
        id: String,
        probabilities: BTreeMap<String, f64>,
        confidence: f64,
    },
    Score {
        id: String,
        score: f64,
        confidence: f64,
    },
    YesNo {
        id: String,
        yes: f64,
        confidence: f64,
    },
}

impl Answer {
    #[must_use]
    pub fn id(&self) -> &str {
        match self {
            Self::Choice { id, .. } | Self::Score { id, .. } | Self::YesNo { id, .. } => id,
        }
    }

    #[must_use]
    pub fn confidence(&self) -> f64 {
        match self {
            Self::Choice { confidence, .. }
            | Self::Score { confidence, .. }
            | Self::YesNo { confidence, .. } => *confidence,
        }
    }

    #[must_use]
    pub fn answers(&self, question: &Question) -> bool {
        matches!(
            (self, question),
            (Self::Choice { .. }, Question::Choice { .. })
                | (Self::Score { .. }, Question::Score { .. })
                | (Self::YesNo { .. }, Question::YesNo { .. })
        ) && self.id() == question.id()
            && (0.0..=1.0).contains(&self.confidence())
    }
}
