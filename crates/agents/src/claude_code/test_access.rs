use super::*;

#[cfg(test)]
impl ClaudeCode {
    pub(crate) fn status(&self) -> Option<&Status> {
        self.status.as_ref()
    }

    pub(crate) fn compactions(&self) -> u64 {
        self.compactions
    }

    pub(crate) fn stalled(&self, limit_ms: i64) -> bool {
        self.quiet_since()
            .is_some_and(|at| (self.clock)() - at >= limit_ms)
    }

    pub(crate) fn observe_completion(
        &mut self,
        observation: Observation,
    ) -> (Option<Status>, bool) {
        self.fold(observation)
    }
}
