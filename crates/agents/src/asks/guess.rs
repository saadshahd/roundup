//! A8048: the next-Ask guess, one cheap call shared by whoever asks while it runs.
use super::*;
use placement::{Guess, GuessRequest};

impl Agents {
    /// A8048: use the same Adapter program as Door launches.
    pub fn guess_call(&self) -> impl Guess + use<> {
        self.launcher.guess().in_project(&self.shared.project_dir)
    }
}

impl Asks {
    /// A8048: one cheap call over the five newest Asks and the Workstreams; a second request
    /// while it runs shares its answer. A failed or empty call answers `None`, quietly.
    pub(super) async fn ask_guess(&self, _ctx: &Ctx) -> Result<contracts::ask::Guess, RpcError> {
        let shared = self.shared.clone();
        let mut answer = {
            let mut flight = lock(&shared.guessing, "Ask guess")?;
            match flight.as_ref().filter(|each| each.borrow().is_none()) {
                Some(running) => running.clone(),
                None => {
                    let earlier = shared
                        .store()?
                        .recent(None, 5)?
                        .into_iter()
                        .map(|ask| ask.text)
                        .collect();
                    let request = GuessRequest::new(earlier, shared.agents.shared.tree()?);
                    let (done, answer) = tokio::sync::watch::channel(None);
                    *flight = Some(answer.clone());
                    let call = shared.clone();
                    tokio::spawn(async move {
                        let text = match call.guess.call(&request).await {
                            Ok(line) => line
                                .lines()
                                .map(str::trim)
                                .find(|line| !line.is_empty())
                                .map(str::to_owned),
                            Err(cause) => {
                                log::warn!("agents: Ask guess: {cause}");
                                None
                            }
                        };
                        let _ = done.send(Some(text));
                    });
                    answer
                }
            }
        };
        let text = match answer.wait_for(|done| done.is_some()).await {
            Ok(done) => done.clone().flatten(),
            Err(_) => None,
        };
        Ok(contracts::ask::Guess { text })
    }
}
