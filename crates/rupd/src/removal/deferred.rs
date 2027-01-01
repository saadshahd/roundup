use std::time::Duration;

use contracts::Actor;

use crate::Daemon;

#[cfg(not(test))]
const RETRY_DELAYS: [Duration; 3] = [
    Duration::from_millis(200),
    Duration::from_secs(1),
    Duration::from_secs(3),
];
#[cfg(test)]
const RETRY_DELAYS: [Duration; 3] = [Duration::from_millis(10); 3];

impl Daemon {
    pub(super) fn finish_deferred<'a>(
        &'a self,
        actor: &'a Actor,
        deferred: agents::Deferred,
    ) -> std::pin::Pin<Box<dyn Future<Output = ()> + Send + 'a>> {
        Box::pin(self.finish_deferred_boxed(actor, deferred))
    }

    async fn finish_deferred_boxed(&self, actor: &Actor, deferred: agents::Deferred) {
        let Some(me) = self.me.get().and_then(std::sync::Weak::upgrade) else {
            self.finish_until_done(actor, deferred).await;
            return;
        };
        let actor = actor.clone();
        tokio::spawn(async move { me.finish_until_done(&actor, deferred).await });
    }

    pub(crate) fn resume_removals(self: &std::sync::Arc<Self>) {
        let me = std::sync::Arc::clone(self);
        tokio::spawn(async move {
            let Ok(unfinished) = me.agents.unfinished_removals().await else {
                return;
            };
            for deferred in unfinished {
                let me = std::sync::Arc::clone(&me);
                tokio::spawn(async move {
                    me.finish_until_done(&Actor::daemon(), deferred).await;
                });
            }
        });
    }

    async fn finish_until_done(&self, actor: &Actor, mut deferred: agents::Deferred) {
        let operation = deferred.operation().to_owned();
        let mut delays = RETRY_DELAYS.iter();
        let mut failures = loop {
            let Err(failures) = deferred.finish().await else {
                return;
            };
            for f in &failures {
                log::warn!(
                    "daemon: removal {operation} of {} failed at {:?} after its reply: {}",
                    f.id,
                    f.step,
                    f.error
                );
            }
            let Some(delay) = delays.next() else {
                break failures;
            };
            backoff(*delay).await;
        };
        failures.retain(|f| !f.id.is_empty());
        self.bus.emit(
            actor.clone(),
            contracts::EventData::RailRemovalFailed {
                operation,
                ids: failures.iter().map(|f| f.id.clone()).collect(),
                text: left_text(&failures),
                causes: failures
                    .into_iter()
                    .map(|f| contracts::RemovalCause {
                        id: f.id,
                        step: f.step,
                        message: f.error.to_string(),
                    })
                    .collect(),
            },
        );
    }
}

fn left_text(failures: &[agents::EndFailure]) -> String {
    use contracts::RemovalStep;
    let left = if failures.iter().any(|f| f.step == RemovalStep::Stop) {
        "a program of it is still running"
    } else if failures.iter().any(|f| f.step == RemovalStep::Save) {
        "its work is not saved yet"
    } else {
        "some of its leftovers are not cleared yet"
    };
    format!("It is removed, but {left}. Roundup will finish when it can.")
}

async fn backoff(delay: Duration) {
    tokio::time::sleep(delay).await;
}
