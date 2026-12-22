use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

use contracts::links::{MAX_MADE, MadeItem, MadeKind};
use contracts::{Actor, ActorKind, Event, EventData};
use rpc::{Bus, RpcError};
use tokio::sync::broadcast::error::{RecvError, TryRecvError};

use crate::deliverables::Publications;
use contracts::deliverable::PublishedTarget;

#[derive(Clone)]
struct Entry {
    order: (u8, i64),
    item: MadeItem,
}

type Kept = HashMap<String, Vec<Entry>>;

pub(crate) struct Made {
    bus: Bus,
    events: parking_lot::Mutex<rpc::Live>,
    pads: Arc<pads::Pads>,
    #[cfg(test)]
    full_reads: std::sync::atomic::AtomicUsize,
    publications: Arc<Publications>,
    kept: parking_lot::Mutex<Option<Kept>>,
    draining: parking_lot::Mutex<()>,
}

fn view(entries: &[Entry]) -> Vec<MadeItem> {
    let extra = entries.len().saturating_sub(MAX_MADE);
    entries.iter().skip(extra).map(|e| e.item.clone()).collect()
}

fn agent_of(actor: &Actor) -> Option<String> {
    (actor.kind == ActorKind::Agent).then(|| actor.id.clone())
}

impl Made {
    pub(crate) fn new(pads: Arc<pads::Pads>, publications: Arc<Publications>, bus: Bus) -> Self {
        Self {
            events: parking_lot::Mutex::new(bus.subscribe()),
            bus,
            #[cfg(test)]
            full_reads: Default::default(),
            pads,
            publications,
            kept: Default::default(),
            draining: Default::default(),
        }
    }

    fn load(&self) -> Result<Kept, RpcError> {
        #[cfg(test)]
        self.full_reads
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let mut kept = Kept::new();
        for pad in self.pads.list_all()? {
            if let Some((agent, entry)) = Self::pad_entry(pad) {
                Self::insert(kept.entry(agent).or_default(), entry);
            }
        }
        self.load_files(&mut kept)?;
        Ok(kept)
    }

    fn load_files(&self, kept: &mut Kept) -> Result<(), RpcError> {
        for (index, (maker, id, title)) in self.publications.made_files()?.into_iter().enumerate() {
            kept.entry(maker)
                .or_default()
                .push(Self::file_entry(index, id, title));
        }
        Ok(())
    }

    fn file_entry(index: usize, id: String, title: String) -> Entry {
        Entry {
            order: (1, index as i64),
            item: MadeItem {
                kind: MadeKind::File,
                id,
                title,
            },
        }
    }

    fn pad_entry(pad: contracts::pad::Pad) -> Option<(String, Entry)> {
        if pad.visibility != contracts::agent::RailVisibility::Shown {
            return None;
        }
        let agent = agent_of(&pad.creator)?;
        let order = (0, pad.incarnation.parse::<i64>().unwrap_or(i64::MAX));
        let item = MadeItem {
            kind: MadeKind::Pad,
            id: pad.name.clone(),
            title: pad.name,
        };
        Some((agent, Entry { order, item }))
    }

    fn insert(list: &mut Vec<Entry>, entry: Entry) {
        let at = list.partition_point(|have| have.order <= entry.order);
        list.insert(at, entry);
    }

    pub(crate) fn read(&self, agent: &str) -> Result<Vec<MadeItem>, RpcError> {
        self.drain()?;
        Ok(self
            .kept
            .lock()
            .as_ref()
            .and_then(|kept| kept.get(agent))
            .map(|entries| view(entries))
            .unwrap_or_default())
    }

    fn drain(&self) -> Result<(), RpcError> {
        let _one = self.draining.lock();
        let mut pending = Vec::new();
        let mut lagged = false;
        {
            let mut events = self.events.lock();
            loop {
                match events.try_recv() {
                    Ok(event) => pending.push(event),
                    Err(TryRecvError::Lagged(_)) => lagged = true,
                    Err(_) => break,
                }
            }
        }
        let first = self.kept.lock().is_none();
        let mut touched = BTreeSet::new();
        let before = self.kept.lock().clone().unwrap_or_default();
        let mut now = before.clone();
        if first || lagged {
            now = self.load()?;
            touched.extend(before.keys().chain(now.keys()).cloned());
        } else {
            for event in pending.iter().filter(|event| Self::moves(event)) {
                self.fold(&mut now, &mut touched, &event.data)?;
            }
        }
        now.retain(|_, entries| !entries.is_empty());
        let changed: Vec<String> = touched
            .into_iter()
            .filter(|agent| {
                before.get(agent).map(|e| view(e)).unwrap_or_default()
                    != now.get(agent).map(|e| view(e)).unwrap_or_default()
            })
            .collect();
        *self.kept.lock() = Some(now);
        if !first {
            for id in changed {
                self.bus.emit(
                    Actor::daemon(),
                    EventData::AgentMade(contracts::agent::NodeId { id }),
                );
            }
        }
        Ok(())
    }

    fn fold(
        &self,
        now: &mut Kept,
        touched: &mut BTreeSet<String>,
        data: &EventData,
    ) -> Result<(), RpcError> {
        let drop_pad = |now: &mut Kept, touched: &mut BTreeSet<String>, name: &str| {
            for (agent, list) in now.iter_mut() {
                let had = list.len();
                list.retain(|e| !(e.item.kind == MadeKind::Pad && e.item.id == name));
                if list.len() != had {
                    touched.insert(agent.clone());
                }
            }
        };
        match data {
            EventData::PadDeleted(pad) => drop_pad(now, touched, &pad.name),
            EventData::PadChanged(_) | EventData::PadRenamed { .. } => {
                let name = match data {
                    EventData::PadChanged(pad) => &pad.name,
                    EventData::PadRenamed {
                        name,
                        previous_name,
                        ..
                    } => {
                        drop_pad(now, touched, previous_name);
                        name
                    }
                    _ => return Ok(()),
                };
                drop_pad(now, touched, name);
                if let Some((agent, entry)) = self.pads.get(name)?.and_then(Self::pad_entry) {
                    touched.insert(agent.clone());
                    Self::insert(now.entry(agent).or_default(), entry);
                }
            }
            EventData::DeliverablePublished { record, .. } => {
                if let Some(agent) = agent_of(&record.maker)
                    && !matches!(record.target, PublishedTarget::External { .. })
                {
                    let next = now
                        .get(&agent)
                        .and_then(|list| list.iter().map(|e| e.order).max())
                        .map_or(0, |(_, last)| last + 1)
                        .max(0);
                    touched.insert(agent.clone());
                    now.entry(agent).or_default().push(Self::file_entry(
                        next as usize,
                        record.id.clone(),
                        record.title.clone(),
                    ));
                }
            }
            _ => {
                touched.extend(now.keys().cloned());
                for list in now.values_mut() {
                    list.retain(|e| e.item.kind != MadeKind::File);
                }
                self.load_files(now)?;
                touched.extend(now.keys().cloned());
            }
        }
        Ok(())
    }

    fn moves(event: &Event) -> bool {
        matches!(
            event.data,
            EventData::PadChanged(_)
                | EventData::PadRenamed { .. }
                | EventData::PadDeleted(_)
                | EventData::DeliverablePublished { .. }
                | EventData::DeliverableChanged
        )
    }

    pub(crate) async fn watch(self: Arc<Self>, mut events: rpc::Live) {
        loop {
            if let Err(err) = self.drain() {
                log::warn!("agent.made: the lists could not be read: {err:?}");
            }
            match events.recv().await {
                Ok(_) | Err(RecvError::Lagged(_)) => {}
                Err(RecvError::Closed) => return,
            }
        }
    }
}

impl crate::Daemon {
    pub(crate) async fn agent_made(
        &self,
        conn: &mut crate::Conn,
        p: contracts::agent::NodeId,
    ) -> Result<Vec<MadeItem>, RpcError> {
        self.agents.guard_reach(&conn.actor, &p.id, true)?;
        self.made.read(&p.id)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::Ordering::Relaxed;

    use serde_json::json;

    use crate::auto_tests::{call, running_daemon};

    #[tokio::test]
    async fn rc8901b_made_reads_nothing_and_equals_a_full_read() {
        let dir = tempfile::tempdir().unwrap();
        let daemon = running_daemon(dir.path());
        let agent = call(&daemon, "rail.createWorkstream", json!({"name": "a"})).await["id"]
            .as_str()
            .unwrap()
            .to_owned();
        daemon.made.drain().unwrap();
        for index in 0..3 {
            call(
                &daemon,
                "pad.create",
                json!({"name": format!("p{index}"), "text": "x"}),
            )
            .await;
        }
        call(
            &daemon,
            "pad.delete",
            json!({"name": "p1", "operation": "rc8901b"}),
        )
        .await;
        daemon.made.drain().unwrap();
        let fresh = daemon.made.load().unwrap();
        let reads = daemon.made.full_reads.load(Relaxed);
        for _ in 0..5 {
            daemon.made.read(&agent).unwrap();
        }
        assert_eq!(
            daemon.made.full_reads.load(Relaxed),
            reads,
            "a read reads no Pad and no file"
        );
        let kept = daemon.made.kept.lock().clone().unwrap();
        for (who, entries) in &fresh {
            let have = kept.get(who).map(|e| super::view(e)).unwrap_or_default();
            assert_eq!(have, super::view(entries));
        }
        assert_eq!(kept.len(), fresh.len());
    }

    #[tokio::test]
    async fn rc8901i_made_after_a_write_equals_a_full_read_before_watch_runs() {
        use crate::auto_tests::as_door;
        let dir = tempfile::tempdir().unwrap();
        let daemon = running_daemon(dir.path());
        let agent = call(&daemon, "rail.createWorkstream", json!({"name": "a"})).await["id"]
            .as_str()
            .unwrap()
            .to_owned();
        daemon.made.read(&agent).unwrap();
        let mut made = Vec::new();
        for name in ["p0", "p1", "p2"] {
            let params = json!({"name": name, "text": "x", "visibility": "shown"});
            made.push(as_door(&daemon, &agent, "pad.create", params).await);
        }
        let params =
            json!({"name": "p0", "newName": "q0", "expectedIncarnation": made[0]["incarnation"]});
        as_door(&daemon, &agent, "pad.rename", params).await;
        let params = json!({"name": "p1", "operation": "rc8901i"});
        as_door(&daemon, &agent, "pad.delete", params).await;
        let fresh = daemon.made.load().unwrap();
        let want = fresh
            .get(&agent)
            .map(|e| super::view(e))
            .unwrap_or_default();
        assert_eq!(want.len(), 2, "the write made items to see");
        assert_eq!(daemon.made.read(&agent).unwrap(), want);
        let reads = daemon.made.full_reads.load(Relaxed);
        daemon.made.read(&agent).unwrap();
        assert_eq!(daemon.made.full_reads.load(Relaxed), reads);
    }

    #[tokio::test]
    async fn rc8901e_seen_is_set_by_the_event_not_the_read() {
        let dir = tempfile::tempdir().unwrap();
        let daemon = running_daemon(dir.path());
        daemon.made.drain().unwrap();
        call(&daemon, "pad.create", json!({"name": "p", "text": "x"})).await;
        let reads = daemon.made.full_reads.load(Relaxed);
        let before = daemon.made.kept.lock().as_ref().map(|k| k.len());
        daemon.made.read("nobody").unwrap();
        assert_eq!(daemon.made.kept.lock().as_ref().map(|k| k.len()), before);
        assert_eq!(daemon.made.full_reads.load(Relaxed), reads);
        daemon.made.drain().unwrap();
        assert_eq!(
            daemon.made.full_reads.load(Relaxed),
            reads,
            "the event is folded into one list, not read from the store"
        );
    }
}
