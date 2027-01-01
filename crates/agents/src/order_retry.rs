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
                .on_state(here!(), move |state| {
                    let mut rail = state.rail();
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

    pub(super) async fn resume_order_retries(self: &Arc<Self>) {
        let due = self
            .on_state(here!(), |state| {
                let retrying = match state.rail().retrying_first_instructions() {
                    Ok(retrying) => retrying,
                    Err(err) => {
                        log::warn!("agents: order retries not resumed: {err}");
                        return Vec::new();
                    }
                };
                let mut due = Vec::new();
                for (delivery, agent, attempt, text) in retrying {
                    if !state
                        .shared()
                        .node(&agent)
                        .is_ok_and(|node| handed_as_message(&node))
                    {
                        continue;
                    }
                    if let Err(err) = state
                        .rail()
                        .stamp_instruction(&delivery, (state.shared().clock)())
                    {
                        log::warn!(
                            "agents: the delivery bound of {agent} was not restarted: {err}"
                        );
                    }
                    due.push((agent, attempt, text));
                }
                due
            })
            .await;
        for (agent, attempt, text) in due {
            self.steer_first_prompt(&agent, &attempt, text);
        }
    }
}

fn handed_as_message(node: &RailNode) -> bool {
    node.door()
        .is_none_or(|door| door.start_attribution.is_none())
        && models::adapter(node.engine().as_deref()).is_ok_and(|adapter| !adapter.delivers_prompt())
}
