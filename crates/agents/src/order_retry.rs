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
                    let mut rail = shared.rail();
                    if rail.instruction_prepared(&delivery)? {
                        rail.note_instruction_try(&delivery)
                    } else {
                        Ok(crate::ORDER_RETRIES)
                    }
                })
                .await;
            match tried {
                Ok(tries) if tries >= crate::ORDER_RETRIES => return result,
                Ok(_) => {}
                Err(err) => log::warn!("agents: a try for {id} was not counted: {err}"),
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
        for (delivery, agent, attempt, text) in retrying {
            if !self.node(&agent).is_ok_and(|node| handed_as_message(&node)) {
                continue;
            }
            if let Err(err) = self.rail().stamp_instruction(&delivery, (self.clock)()) {
                log::warn!("agents: the delivery bound of {agent} was not restarted: {err}");
            }
            self.steer_first_prompt(&agent, &attempt, text);
        }
    }
}

fn handed_as_message(node: &RailNode) -> bool {
    node.door()
        .is_none_or(|door| door.start_attribution.is_none())
        && models::adapter(node.engine().as_deref()).is_ok_and(|adapter| !adapter.delivers_prompt())
}
