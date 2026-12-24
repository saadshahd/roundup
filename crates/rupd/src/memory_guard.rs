use std::collections::HashSet;

use agents::guard::{self, End, Helped, Live};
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
    pub fn start_memory_guard(&self, retained: &[std::path::PathBuf]) -> std::io::Result<()> {
        let (ends, mut ended) = tokio::sync::mpsc::unbounded_channel::<End>();
        let (counts, mut counted) = tokio::sync::mpsc::unbounded_channel::<(String, usize)>();
        let (stopped, mut stops) =
            tokio::sync::mpsc::unbounded_channel::<contracts::guard::Program>();
        let agents = std::sync::Arc::clone(&self.agents);
        let named = std::sync::Arc::clone(&self.agents);
        let running = std::sync::Arc::clone(&self.agents);
        let live = std::sync::Arc::clone(&self.agents);
        let listed = std::sync::Arc::clone(&self.agents);
        let serving = std::sync::Arc::clone(&self.agents);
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
            move || listed.named_ports(),
            self.data_dir.clone().into_os_string(),
            self.observers
                .idle_helper_window
                .unwrap_or(std::time::Duration::from_secs(600)),
        );
        let agent_ended = source.agent_ended();
        agent_ended();
        let (notify, changes) = std::sync::mpsc::channel::<()>();
        let park = guard::Park::default();
        park.wake();
        let present = std::sync::Arc::clone(&self.agents);
        {
            let (park, notify) = (park.clone(), notify.clone());
            self.agents.on_server_named(move || {
                park.wake();
                let _ = notify.send(());
            });
        }
        let tick = guard::parked_without_program(
            park.clone(),
            move || !present.running_programs().is_empty() || !present.named_ports().is_empty(),
            guard::on_changes(changes),
        );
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
                            if !tracked.live_agents().contains(&status.id) {
                                agent_ended();
                            }
                            true
                        }
                        EventData::TerminalChanged => true,
                        _ => false,
                    },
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
            move |agent, ports| serving.serving(agent, ports),
        )?;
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

async fn tell(reader: &Reader, end: &End) {
    let body = end.note();
    let mut targets = vec![(end.agent.clone(), body.clone())];
    if let Ok(nodes) = reader.rail().await
        && let Some(door) = crate::rail_index::RailIndex::new(&nodes).workstream_of(&end.agent)
    {
        targets.push((door.id.clone(), format!("Agent {}: {body}", end.agent)));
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
