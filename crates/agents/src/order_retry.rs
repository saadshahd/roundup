use super::*;
use crate::core::here;
use crate::steer_error::SteerError;

impl Shared {
    pub(super) async fn pause_between_tries(&self) {
        tokio::time::sleep(self.order_pause).await;
    }

    pub(super) async fn coordinate_with_retries(
        self: &Arc<Self>,
        id: &str,
        attempt: &str,
        prompt: &str,
        delivery: Option<&str>,
    ) -> Result<u32, SteerError> {
        loop {
            let result = self
                .coordinate(Actor::daemon(), id, Some(attempt), prompt.to_owned())
                .await;
            let (Err(SteerError::Refused(error)), Some(delivery)) = (&result, delivery) else {
                return result;
            };
            if !matches!(error, PromptError::Rail(_)) {
                return result;
            }
            let delivery = delivery.to_owned();
            let tried = self
                .on_core(here!(), move |shared| {
                    shared.rail().note_instruction_try(&delivery)
                })
                .await;
            match tried {
                Ok(tries) if tries < crate::ORDER_RETRIES => {}
                _ => return result,
            }
            self.pause_between_tries().await;
        }
    }

    pub(super) fn resume_order_retries(&self) {
        let retrying = match self.rail().retrying_first_instructions() {
            Ok(retrying) => retrying,
            Err(err) => {
                log::warn!("agents: order retries not resumed: {err}");
                return;
            }
        };
        for (agent, attempt, text) in retrying {
            self.steer_first_prompt(&agent, &attempt, text);
        }
    }
}
