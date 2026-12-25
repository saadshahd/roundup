use contracts::Actor;
use rpc::RpcError;

use super::retained;
use crate::Daemon;

impl Daemon {
    pub(super) fn finish_deferred<'a>(
        &'a self,
        actor: &'a Actor,
        operation: &'a str,
        deferred: agents::Deferred,
    ) -> std::pin::Pin<Box<dyn Future<Output = ()> + Send + 'a>> {
        Box::pin(self.finish_deferred_boxed(actor, operation, deferred))
    }

    async fn finish_deferred_boxed(
        &self,
        actor: &Actor,
        operation: &str,
        deferred: agents::Deferred,
    ) {
        let Some(me) = self.me.get().and_then(std::sync::Weak::upgrade) else {
            self.restore_after(actor, operation, deferred.finish().await)
                .await;
            return;
        };
        let (actor, operation) = (actor.clone(), operation.to_owned());
        tokio::spawn(async move {
            let finished = deferred.finish().await;
            me.restore_after(&actor, &operation, finished).await;
        });
    }

    async fn restore_after(
        &self,
        actor: &Actor,
        operation: &str,
        finished: Result<(), Vec<agents::EndFailure>>,
    ) {
        let Err(failures) = finished else { return };
        for f in &failures {
            log::warn!(
                "daemon: removal {operation} of {} failed at {:?} after its reply: {}",
                f.id,
                f.step,
                f.error
            );
        }
        let failed: Vec<String> = failures.iter().map(|f| f.id.clone()).collect();
        let mut finished = Vec::new();
        let restored = match self.agents.rail_deletion(actor, operation).await {
            Ok(Some(receipt)) => match retained(&receipt) {
                Ok(deletion) => {
                    let roots = if receipt.selection.is_empty() {
                        vec![deletion.id.clone()]
                    } else {
                        receipt.selection.clone()
                    };
                    if failed.iter().all(|id| roots.contains(id)) {
                        finished = roots
                            .into_iter()
                            .filter(|id| !failed.contains(id))
                            .collect();
                    }
                    let p = contracts::agent::DeletionParams {
                        project: deletion.project.clone(),
                        operation: operation.to_owned(),
                    };
                    self.rail_removal(actor, p, true).await.map(|_| ())
                }
                Err(err) => Err(err),
            },
            Ok(None) => Ok(()),
            Err(err) => Err(err),
        };
        let restored = match restored {
            Ok(()) if !finished.is_empty() => {
                self.retain_finished(actor, operation, finished).await
            }
            other => other,
        };
        if let Err(err) = restored {
            log::warn!("daemon: could not restore removal {operation}: {err}");
            return;
        }
        self.bus.emit(
            actor.clone(),
            contracts::EventData::RailRemovalFailed {
                operation: operation.to_owned(),
                ids: failures
                    .iter()
                    .map(|f| f.id.clone())
                    .filter(|id| !id.is_empty())
                    .collect(),
                text: "Couldn't finish removing it. It is back on the Rail; try again.".to_owned(),
                causes: failures
                    .into_iter()
                    .filter(|f| !f.id.is_empty())
                    .map(|f| contracts::RemovalCause {
                        id: f.id,
                        step: f.step,
                        message: f.error.to_string(),
                    })
                    .collect(),
            },
        );
    }

    async fn retain_finished(
        &self,
        actor: &Actor,
        operation: &str,
        ids: Vec<String>,
    ) -> Result<(), RpcError> {
        self.agents.forget_restored_deletion(operation).await?;
        let p = contracts::agent::RemoveSelectionParams {
            ids,
            operation: Some(
                operation
                    .to_owned()
                    .try_into()
                    .map_err(RpcError::internal)?,
            ),
        };
        self.remove_selection_ending(actor, p, false)
            .await
            .map(|_| ())
    }
}
