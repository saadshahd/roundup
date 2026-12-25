use rpc::RpcError;

use crate::Agents;
use crate::core::here;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Provider {
    ClaudeCode,
    Codex,
    Pi,
}

impl Provider {
    pub fn name(self) -> &'static str {
        match self {
            Self::ClaudeCode => "Claude Code",
            Self::Codex => "Codex",
            Self::Pi => "pi",
        }
    }

    fn unavailable(self) -> Option<Outcome> {
        (self != Self::ClaudeCode)
            .then(|| Outcome::Unavailable(format!("rewind unavailable for {}", self.name())))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    Rewound,
    Unavailable(String),
    Failed(String),
}

impl Agents {
    pub fn provider(&self, _id: &str) -> Provider {
        Provider::ClaudeCode
    }

    pub async fn rewind_native(&self, id: &str, provider: Provider, turn: &str) -> Outcome {
        if let Some(unavailable) = provider.unavailable() {
            return unavailable;
        }
        let key = id.to_owned();
        let saved = match self
            .shared
            .on_core(here!(), move |shared| {
                crate::rail::agent_id(&key).and_then(|id| shared.rail().conversation(id))
            })
            .await
        {
            Ok(Some(saved)) => saved,
            Ok(None) => return Outcome::Failed("it has no saved conversation yet".into()),
            Err(error) => return Outcome::Failed(RpcError::from(error).message),
        };
        match self
            .launcher
            .rewind_files(&saved.0, std::path::Path::new(&saved.1), turn)
            .await
        {
            Ok(()) => Outcome::Rewound,
            Err(why) => Outcome::Failed(why.to_string()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn m5159b_a_provider_without_rewind_reports_unavailable() {
        assert_eq!(Provider::ClaudeCode.unavailable(), None);
        assert_eq!(
            Provider::Codex.unavailable(),
            Some(Outcome::Unavailable("rewind unavailable for Codex".into()))
        );
        assert_eq!(
            Provider::Pi.unavailable(),
            Some(Outcome::Unavailable("rewind unavailable for pi".into()))
        );
    }
}
