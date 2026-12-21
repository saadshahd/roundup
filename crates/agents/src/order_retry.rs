use super::*;
use crate::steer_error::SteerError;

impl Shared {
    pub(super) async fn pause_between_tries(&self) {
        tokio::time::sleep(self.order_pause).await;
    }

    /// R8883a: the inbox write of a first prompt is made again, with `order_pause` between tries,
    /// when the write itself fails; a refusal before any write (the inbox not accepting, the Agent gone or busy) is reported at once; the tries are counted
    /// on the delivery, so a reopen goes on from the count.
    pub(super) async fn coordinate_with_retries(
        &self,
        id: &str,
        attempt: &str,
        prompt: &str,
        delivery: Option<&str>,
    ) -> Result<(), SteerError> {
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
            match self.rail().note_instruction_try(delivery) {
                Ok(tries) if tries < crate::ORDER_RETRIES => {}
                _ => return result,
            }
            self.pause_between_tries().await;
        }
    }

    /// R8883a: a reopen drops the task of a delivery whose write was refused and is still
    /// `prepared`, so write it again from its saved count.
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
