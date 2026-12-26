use super::*;
use crate::core::here;
use contracts::workstream::QueueEntry;

impl Agents {
    pub async fn queue_entries(&self) -> Result<Vec<QueueEntry>, RpcError> {
        self.shared
            .on_core(here!(), |shared| {
                shared.rail().queue_entries().map_err(RpcError::from)
            })
            .await
    }

    pub async fn queue_push(&self, workstream: &str, after: u32) -> Result<(), RpcError> {
        let workstream = workstream.to_owned();
        self.shared
            .on_core(here!(), move |shared| {
                shared
                    .rail()
                    .queue_push(&workstream, after)
                    .map_err(RpcError::from)
            })
            .await
    }

    pub async fn queue_remove(&self, workstream: &str) -> Result<bool, RpcError> {
        let workstream = workstream.to_owned();
        self.shared
            .on_core(here!(), move |shared| {
                shared
                    .rail()
                    .queue_remove(&workstream)
                    .map_err(RpcError::from)
            })
            .await
    }

    pub async fn queue_fail(
        &self,
        workstream: &str,
        failure: Option<(i64, &str)>,
    ) -> Result<(), RpcError> {
        let workstream = workstream.to_owned();
        let failure = failure.map(|(code, message)| (code, message.to_owned()));
        self.shared
            .on_core(here!(), move |shared| {
                shared
                    .rail()
                    .queue_fail(
                        &workstream,
                        failure
                            .as_ref()
                            .map(|(code, message)| (*code, message.as_str())),
                    )
                    .map_err(RpcError::from)
            })
            .await
    }
}
