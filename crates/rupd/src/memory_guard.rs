//! AMG2–AMG4, AMG9, AMG10: starts the memory guard's sampler, tells the Agent and its Door of
//! each end, and logs each ended Agent whose left processes it ended.

use std::collections::HashSet;

use agents::guard::{self, End, Helped, Live};
use contracts::agent::NodeKind;
use contracts::{Actor, EventData};
use serde_json::json;

use crate::Daemon;
use crate::digest::Reader;

pub(crate) fn own_sockets(
    retained: &[std::path::PathBuf],
) -> std::io::Result<Vec<std::ffi::OsString>> {
    Ok(std::iter::once(rpc::socket_path()?)
        .chain(retained.iter().cloned())
        .map(std::path::PathBuf::into_os_string)
        .collect())
}

impl Daemon {
    /// Start the sampler on its own thread, and a task that sends each end's note. The thread
    /// lives as long as the Daemon process. `retained` are the sockets this Daemon also answers
    /// on for programs an earlier run started; call it after the reattach, so a retained Agent
    /// is live before the sampler first looks (AMG10).
    pub fn start_memory_guard(&self, retained: &[std::path::PathBuf]) -> std::io::Result<()> {
        let (ends, mut ended) = tokio::sync::mpsc::unbounded_channel::<End>();
        let (counts, mut counted) = tokio::sync::mpsc::unbounded_channel::<(String, usize)>();
        let (stopped, mut stops) =
            tokio::sync::mpsc::unbounded_channel::<contracts::guard::Program>();
        let agents = std::sync::Arc::clone(&self.agents);
        let named = std::sync::Arc::clone(&self.agents);
        let running = std::sync::Arc::clone(&self.agents);
        let live = std::sync::Arc::clone(&self.agents);
        let refused = std::sync::Arc::clone(&self.refused);
        let announce = self.bus.clone();
        let source = Live::new(
            own_sockets(retained)?,
            self.agents.claude_program(),
            move || {
                agents
                    .guardable_programs()
                    .into_iter()
                    .map(|(_, pid)| pid)
                    .collect::<HashSet<u32>>()
            },
            move || {
                running
                    .running_programs()
                    .into_iter()
                    .map(|(_, pid)| pid)
                    .collect::<HashSet<u32>>()
            },
            move || live.live_agents(),
            self.data_dir.clone().into_os_string(),
            self.observers
                .idle_helper_window
                .unwrap_or(std::time::Duration::from_secs(600)),
        );
        let agent_ended = source.agent_ended();
        agent_ended();
        // ISE8838e: with no Agent program the sampler parks; an owned Terminal opening or an Agent's status
        // change, which follows the program's registration, wakes it. AMG10: an Agent's end is a
        // status change too, so the sampler reads what the Agent left even when it was the last.
        // AMG9: the sampler reads on a change, not on a tick.
        let (notify, changes) = std::sync::mpsc::channel::<()>();
        let park = guard::Park::default();
        park.wake();
        let present = std::sync::Arc::clone(&self.agents);
        let tick = guard::parked_without_program(
            park.clone(),
            move || !present.running_programs().is_empty(),
            guard::on_changes(changes),
        );
        // The platform's process and pressure notices wake the guard like the events below.
        let notices = {
            let (park, notify) = (park.clone(), notify.clone());
            guard::notices(move || {
                park.wake();
                let _ = notify.send(());
            })?
        };
        let tracked = std::sync::Arc::clone(&self.agents);
        let mut events = self.bus.subscribe();
        tokio::spawn(async move {
            loop {
                let changed = match events.recv().await {
                    Ok(event) => match &event.data {
                        EventData::AgentStatus(status) => {
                            // AMG10: a status of an Agent whose run is no longer live is its end.
                            if !tracked.live_agents().contains(&status.id) {
                                agent_ended();
                            }
                            true
                        }
                        EventData::TerminalChanged => true,
                        _ => false,
                    },
                    // A lagged receiver may have missed an end.
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {
                        agent_ended();
                        true
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                };
                if changed {
                    notices.track(
                        &tracked
                            .running_programs()
                            .into_iter()
                            .map(|(_, pid)| pid)
                            .collect(),
                    );
                    park.wake();
                    let _ = notify.send(());
                }
            }
        });
        guard::spawn(
            source,
            self.observers.memory_budget,
            true,
            tick,
            move |end| {
                named.note_guard_end(&end.agent);
                let _ = ends.send(end);
            },
            move |agent, n| {
                let _ = counts.send((agent, n));
            },
            move |note| match note {
                Helped::Stopped(program) => {
                    let _ = stopped.send(program);
                }
                Helped::Refused(programs) => {
                    *refused.lock() = programs;
                    announce.emit(Actor::daemon(), EventData::GuardRefused);
                }
            },
        )?;
        // AMG4: the sampler hands the count over, so its thread writes no log.
        tokio::spawn(async move {
            while let Some((agent, n)) = counted.recv().await {
                log::info!("memory guard: ended {n} processes left by Agent {agent}");
            }
        });
        tokio::spawn(async move {
            while let Some(program) = stops.recv().await {
                log::info!(
                    "memory guard: stopped idle {} of Agent {}",
                    program.name,
                    program.agent
                );
            }
        });
        let reader = self.reader();
        tokio::spawn(async move {
            while let Some(end) = ended.recv().await {
                tell(&reader, &end).await;
            }
        });
        Ok(())
    }
}

/// The note to the Agent whose process ended, and to the Door it belongs to: one each.
async fn tell(reader: &Reader, end: &End) {
    let body = end.note();
    let mut targets = vec![(end.agent.clone(), body.clone())];
    if let Ok(nodes) = reader.rail().await {
        let mut at = nodes.iter().find(|n| n.id == end.agent);
        while let Some(node) = at {
            if node.kind() == NodeKind::Workstream {
                targets.push((node.id.clone(), format!("Agent {}: {body}", end.agent)));
                break;
            }
            at = node
                .parent
                .as_ref()
                .and_then(|parent| nodes.iter().find(|n| &n.id == parent));
        }
    }
    for (to, body) in targets {
        let sent = reader
            .call::<contracts::message::Message>(
                "message",
                "message.send",
                json!({"to": to, "kind": "note", "body": body}),
                Actor::daemon(),
            )
            .await;
        if let Err(err) = sent {
            log::warn!("memory guard: note to {to} not sent: {err}");
        }
    }
}
