use super::*;
use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Default)]
pub(crate) struct Durable {
    recorded: AtomicU64,
    kept: tokio::sync::Mutex<u64>,
}

impl Durable {
    pub(crate) fn note(&self, rows_written: u64) {
        self.recorded.store(rows_written, Ordering::SeqCst);
    }

    pub(crate) fn recorded(&self) -> u64 {
        self.recorded.load(Ordering::SeqCst)
    }
}

impl Shared {
    pub(crate) async fn keep_record(self: &Arc<Self>) {
        let durable = &self.rail_view.durable;
        let mut kept = durable.kept.lock().await;
        let recorded = durable.recorded();
        if *kept == recorded {
            return;
        }
        let log = self
            .on_state(crate::core::here!(), |state| state.rail().write_ahead_log())
            .await;
        let Some(log) = log else {
            return;
        };
        let synced = crate::lane::unlaned()
            .blocking(move || std::fs::File::open(log)?.sync_data())
            .await;
        match synced {
            Err(err) if err.kind() != std::io::ErrorKind::NotFound => {
                log::warn!("agents: a power loss could take back the last Rail records: {err}");
            }
            _ => *kept = recorded,
        }
    }

    #[cfg(test)]
    pub(crate) async fn record_kept(&self) -> bool {
        let durable = &self.rail_view.durable;
        *durable.kept.lock().await == durable.recorded()
    }
}

#[cfg(test)]
mod tests {
    use rpc::Module;

    use crate::tests::{owner_agents, shared_over_temp_dir};

    #[tokio::test]
    async fn eo1e_a_call_answers_once_the_disk_holds_its_record() {
        let (dir, bus, shared) = shared_over_temp_dir(std::sync::Arc::new(|| 0));
        let agents = owner_agents(std::sync::Arc::clone(&shared), dir.path());
        let ctx = rpc::Ctx {
            actor: contracts::Actor {
                kind: contracts::ActorKind::User,
                id: "you".into(),
                parent: None,
            },
            bus,
            touches: std::sync::Arc::new(provenance::Touches::in_memory().unwrap()),
        };
        let before = shared.rail_view.durable.recorded();

        let params = serde_json::json!({"name": "team", "parent": null});
        agents
            .call(&ctx, "rail.createWorkstream", params)
            .await
            .unwrap();

        assert_ne!(shared.rail_view.durable.recorded(), before);
        assert!(shared.record_kept().await);
    }
}
