use super::*;
use contracts::agent::InstructionState;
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

fn sync(log: std::path::PathBuf) -> Result<(), RpcError> {
    match std::fs::File::open(log).and_then(|log| log.sync_data()) {
        Err(err) if err.kind() != std::io::ErrorKind::NotFound => Err(RpcError::unknown_outcome(
            format!("the disk refused the record, so a power loss could undo it: {err}"),
        )),
        _ => Ok(()),
    }
}

impl Shared {
    pub(crate) async fn keep_record(self: &Arc<Self>) -> Result<(), RpcError> {
        let durable = &self.rail_view.durable;
        let mut kept = durable.kept.lock().await;
        let recorded = durable.recorded();
        if *kept == recorded {
            return Ok(());
        }
        let log = self
            .on_state(crate::core::here!(), |state| state.rail().write_ahead_log())
            .await;
        let Some(log) = log else {
            return Ok(());
        };
        crate::lane::unlaned().blocking(move || sync(log)).await?;
        *kept = recorded;
        Ok(())
    }

    pub(crate) fn keep_typing(&self, delivery: &str) -> Result<(), RpcError> {
        let log = {
            let mut rail = self.rail();
            rail.instruction_state(delivery, InstructionState::Uncertain)?;
            rail.write_ahead_log()
        };
        log.map_or(Ok(()), sync).map_err(|err| {
            match self
                .rail()
                .instruction_state(delivery, InstructionState::Prepared)
            {
                Ok(()) => RpcError::internal(err.message),
                Err(unsaved) => unsaved.into(),
            }
        })
    }

    #[cfg(test)]
    pub(crate) async fn record_kept(&self) -> bool {
        let durable = &self.rail_view.durable;
        *durable.kept.lock().await == durable.recorded()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use rpc::Module;

    use crate::tests::{owner_agents, shared_over_temp_dir};

    fn user(bus: rpc::Bus) -> rpc::Ctx {
        rpc::Ctx {
            actor: contracts::Actor {
                kind: contracts::ActorKind::User,
                id: "you".into(),
                parent: None,
            },
            bus,
            touches: Arc::new(provenance::Touches::in_memory().unwrap()),
        }
    }

    #[tokio::test]
    async fn eo1e_a_call_answers_once_the_disk_holds_its_record() {
        let (dir, bus, shared) = shared_over_temp_dir(Arc::new(|| 0));
        let agents = owner_agents(Arc::clone(&shared), dir.path());
        let before = shared.rail_view.durable.recorded();

        let params = serde_json::json!({"name": "team", "parent": null});
        agents
            .call(&user(bus), "rail.createWorkstream", params)
            .await
            .unwrap();

        assert_ne!(shared.rail_view.durable.recorded(), before);
        assert!(shared.record_kept().await);
    }

    #[tokio::test]
    async fn eo1f_a_call_whose_record_the_disk_refuses_fails() {
        let (dir, bus, shared) = shared_over_temp_dir(Arc::new(|| 0));
        let agents = owner_agents(Arc::clone(&shared), dir.path());
        shared
            .rail()
            .insert(contracts::agent::NodeKind::Workstream, "first", None, None)
            .unwrap();
        let log = dir.path().join("agents.db-wal");
        std::fs::remove_file(&log).unwrap();
        std::os::unix::fs::symlink(&log, &log).unwrap();

        let params = serde_json::json!({"name": "team", "parent": null});
        let refused = agents
            .call(&user(bus), "rail.createWorkstream", params)
            .await
            .unwrap_err();

        assert_eq!(refused.code, rpc::code::UNKNOWN_OUTCOME);
    }
}
