use std::sync::Arc;
use std::time::Duration;

use contracts::{Actor, Event, EventData, Kind};
use tokio::sync::broadcast::error::RecvError;

use crate::digest::Reader;

pub async fn resume_turns(reader: Reader, agents: Arc<agents::Agents>, mut events: rpc::Live) {
    loop {
        let busy = rpc::busy::pass("resume_turn");
        for id in agents.take_due_resumes().await {
            let sent = reader
                .call::<contracts::message::Message>(
                    "message",
                    "message.send",
                    serde_json::json!({"to": id, "kind": "note", "body": agents::RESUME_BODY}),
                    Actor::daemon(),
                )
                .await;
            if let Err(err) = sent {
                log::warn!("resume of {id} not sent: {err}");
            }
        }
        drop(busy);
        let wait = agents
            .until_next_resume()
            .await
            .unwrap_or(Duration::from_secs(3600));
        if !wait_for_wake(&agents, &mut events, wait).await {
            return;
        }
    }
}

async fn wait_for_wake(agents: &agents::Agents, events: &mut rpc::Live, wait: Duration) -> bool {
    let sleep = tokio::time::sleep(wait);
    tokio::pin!(sleep);
    loop {
        tokio::select! {
            event = events.recv() => match event {
                Ok(Event { data: EventData::MessageSent(m), .. }) => {
                    if m.body != agents::RESUME_BODY {
                        agents.withdraw_resume(&m.to).await;
                    }
                    return true;
                }
                Ok(Event { data: EventData::AgentStatus(s), .. })
                    if matches!(s.status.kind, Kind::Error | Kind::Blocked) =>
                {
                    return true;
                }
                Ok(Event { data: EventData::RailChanged, .. })
                | Err(RecvError::Lagged(_)) => return true,
                Ok(_) => continue,
                Err(RecvError::Closed) => return false,
            },
            () = sleep.as_mut() => return true,
        }
    }
}
