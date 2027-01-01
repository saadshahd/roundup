use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Weak};

use contracts::project::ResourcesChangedEvent;
use rpc::RpcError;

use crate::load::{LiveMachine, Machine, Owner, READ_EVERY, cores, loads};
use crate::{Conn, Daemon};

impl Daemon {
    #[expect(clippy::disallowed_methods, reason = "LN11662 exception")]
    pub fn start_mac_load(self: &Arc<Self>, retained: &[PathBuf]) -> std::io::Result<()> {
        let daemon = Arc::downgrade(self);
        let machine = Arc::new(parking_lot::Mutex::new(LiveMachine::new(
            crate::memory_guard::own_sockets(retained)?,
            self.data_dir.clone().into_os_string(),
        )));
        let nodes = Arc::new(parking_lot::Mutex::new(None));
        tokio::spawn(async move {
            let mut timer = tokio::time::interval(READ_EVERY);
            timer.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            timer.tick().await;
            loop {
                timer.tick().await;
                let Some(daemon) = Weak::upgrade(&daemon) else {
                    break;
                };
                let machine = Arc::clone(&machine);
                let read = Arc::clone(&daemon);
                let nodes = Arc::clone(&nodes);
                let Ok((averages, now)) = tokio::task::spawn_blocking(move || {
                    read.prime_owners(&mut nodes.lock());
                    let mut machine = machine.lock();
                    let averages = machine.read();
                    (
                        averages,
                        loads(&mut *machine, || read.load_owners(&mut nodes.lock())),
                    )
                })
                .await
                else {
                    break;
                };
                if let Some((one, five)) = averages
                    && let Some(mac) = daemon.resources.set_mac(one, five, cores())
                {
                    daemon.bus.emit(
                        contracts::Actor::daemon(),
                        contracts::EventData::MacLoadChanged(mac),
                    );
                }
                for id in daemon.resources.set_loads(now) {
                    daemon
                        .bus
                        .emit(contracts::Actor::daemon(), daemon.resources_changed(id));
                }
            }
        });
        Ok(())
    }

    fn prime_owners(&self, cached: &mut Option<(u64, Vec<OwnerNode>)>) {
        if cached.is_none() {
            drop(self.load_owners(cached));
        }
    }

    fn load_owners(&self, cached: &mut Option<(u64, Vec<OwnerNode>)>) -> Vec<Owner> {
        let programs: HashMap<String, u32> = self.agents.running_programs().into_iter().collect();
        let mark = self.agents.rail_mark();
        if cached.as_ref().is_none_or(|(at, _)| *at != mark) {
            let Ok(nodes) = self.rail.tree() else {
                return Vec::new();
            };
            let nodes = nodes
                .into_iter()
                .map(|node| OwnerNode {
                    done: node
                        .status()
                        .is_some_and(|status| status.kind == contracts::Kind::Done),
                    worktree: node.worktree().map(|w| {
                        let path = PathBuf::from(w.path);
                        std::fs::canonicalize(&path).unwrap_or(path)
                    }),
                    id: node.base.id,
                })
                .collect();
            *cached = Some((mark, nodes));
        }
        let Some((_, nodes)) = cached else {
            return Vec::new();
        };
        nodes
            .iter()
            .filter_map(|node| {
                let program = programs.get(&node.id).copied();
                if program.is_none() && node.done {
                    return None;
                }
                Some(Owner {
                    program,
                    id: node.id.clone(),
                    worktree: node.worktree.clone(),
                })
            })
            .collect()
    }

    pub(crate) async fn mac_load(
        &self,
        _conn: &mut Conn,
        _params: (),
    ) -> Result<Option<contracts::project::MacLoad>, RpcError> {
        Ok(self.resources.mac_load())
    }

    pub(crate) async fn agent_loads(
        &self,
        _conn: &mut Conn,
        _params: (),
    ) -> Result<Vec<ResourcesChangedEvent>, RpcError> {
        Ok(self.resources.all_loads())
    }

    pub(crate) fn resources_changed(&self, id: String) -> contracts::EventData {
        let load = self.resources.load_of(&id);
        contracts::EventData::AgentResourcesChanged(ResourcesChangedEvent { id, load })
    }
}

pub(crate) struct OwnerNode {
    id: String,
    done: bool,
    worktree: Option<PathBuf>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ci_models_list_late_db_read_owners_are_read_before_the_first_reading_lands() {
        let dir = tempfile::tempdir().unwrap();
        let daemon = crate::test_daemon(dir.path()).unwrap();
        let mut cached = None;
        daemon.prime_owners(&mut cached);
        assert_eq!(
            cached.as_ref().map(|(at, _)| *at),
            Some(daemon.agents.rail_mark())
        );
    }

    #[test]
    fn ci_models_list_late_db_read_owners_are_read_once_per_rail_mark() {
        let dir = tempfile::tempdir().unwrap();
        let daemon = crate::test_daemon(dir.path()).unwrap();
        let mark = daemon.agents.rail_mark();
        let mut cached = None;
        assert!(daemon.load_owners(&mut cached).is_empty());
        assert_eq!(cached.as_ref().map(|(at, _)| *at), Some(mark));
        cached = Some((
            mark,
            vec![OwnerNode {
                id: "kept".to_owned(),
                done: false,
                worktree: None,
            }],
        ));
        let owners = daemon.load_owners(&mut cached);
        assert_eq!(owners.len(), 1);
        assert_eq!(owners[0].id, "kept");
    }
}
