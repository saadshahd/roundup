use std::sync::Arc;

use crate::Shared;
use crate::agent::Runs;
use crate::core::here;

impl Shared {
    pub(crate) async fn unacked_interrupt(self: &Arc<Self>, id: &str, name: &str) -> String {
        let key = id.to_owned();
        let running = self
            .on_state(here!(), move |state| {
                state
                    .runs()
                    .agent(&key)
                    .and_then(|agent| agent.facts.tool_call.as_ref())
                    .filter(|tracked| {
                        tracked.call.state == contracts::agent::ToolCallState::Running
                    })
                    .map(|tracked| {
                        let age = ((state.shared().clock)() - tracked.call.started).max(0) / 1000;
                        format!(
                            "running tool call: {} (started {age}s ago)",
                            tracked.call.tool
                        )
                    })
                    .unwrap_or_else(|| "no tool call is known".to_owned())
            })
            .await;
        format!(
            "{name} did not acknowledge the interrupt; Escape written; outcome uncertain; do not retry; {running}"
        )
    }
}
