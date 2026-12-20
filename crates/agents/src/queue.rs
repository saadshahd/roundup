//! A3195, A3197: the Queue, as the Daemon reads and changes it.
use super::*;
use contracts::workstream::QueueEntry;

impl Agents {
    pub fn queue_entries(&self) -> Result<Vec<QueueEntry>, RpcError> {
        Ok(self.shared.rail().queue_entries()?)
    }

    pub fn queue_push(&self, workstream: &str, after: u32) -> Result<(), RpcError> {
        Ok(self.shared.rail().queue_push(workstream, after)?)
    }

    pub fn queue_remove(&self, workstream: &str) -> Result<bool, RpcError> {
        Ok(self.shared.rail().queue_remove(workstream)?)
    }

    pub fn queue_fail(
        &self,
        workstream: &str,
        failure: Option<(i64, &str)>,
    ) -> Result<(), RpcError> {
        Ok(self.shared.rail().queue_fail(workstream, failure)?)
    }
}
