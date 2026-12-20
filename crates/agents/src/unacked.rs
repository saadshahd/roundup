use crate::Shared;
use crate::agent::Runs;

impl Shared {
    pub(crate) fn unacked_interrupt(&self, id: &str, name: &str) -> String {
        let running = self
            .runs()
            .agent(id)
            .and_then(|agent| agent.facts.tool_call.as_ref())
            .filter(|tracked| tracked.call.state == contracts::agent::ToolCallState::Running)
            .map(|tracked| {
                let age = ((self.clock)() - tracked.call.started).max(0) / 1000;
                format!(
                    "running tool call: {} (started {age}s ago)",
                    tracked.call.tool
                )
            })
            .unwrap_or_else(|| "no tool call is known".to_owned());
        format!(
            "{name} did not acknowledge the interrupt; Escape written; outcome uncertain; do not retry; {running}"
        )
    }
}
