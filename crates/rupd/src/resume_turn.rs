use std::sync::Arc;
use std::time::Duration;

use contracts::{Actor, Event, EventData};
use tokio::sync::broadcast::error::RecvError;

use crate::digest::Reader;

pub async fn resume_turns(reader: Reader, agents: Arc<agents::Agents>, mut events: rpc::Live) {
    loop {
        let busy = rpc::busy::pass("resume_turn");
        for id in agents.take_due_resumes() {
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
            .unwrap_or(Duration::from_secs(3600));
        tokio::select! {
            event = events.recv() => match event {
                Ok(Event { data: EventData::MessageSent(m), .. }) if m.body != agents::RESUME_BODY => {
                    agents.withdraw_resume(&m.to);
                }
                Ok(_) | Err(RecvError::Lagged(_)) => {}
                Err(RecvError::Closed) => return,
            },
            () = tokio::time::sleep(wait) => {}
        }
    }
}
