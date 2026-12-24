use std::sync::Arc;

use contracts::event::EventData;
use contracts::share::{GuestAgent, ShareSnapshot};
use serde_json::json;

use crate::connection::Frame;
use crate::{Conn, Daemon};
use rpc::RpcError;

impl Daemon {
    pub(crate) fn push_to_guest(&self, conn: &Conn) {
        let Some(guest) = conn.guest.clone() else {
            return;
        };
        let (Some(daemon), Ok(mut events)) = (
            self.me.get().and_then(std::sync::Weak::upgrade),
            self.bus.subscribe_after(Default::default()),
        ) else {
            return;
        };
        let frames = conn.events.clone();
        tokio::spawn(async move {
            let mut last = None;
            loop {
                if !daemon.guest_holds(&guest) {
                    return;
                }
                if let Ok(push) = daemon.snapshot_push(&guest.workstream).await
                    && last.as_ref() != Some(&push)
                {
                    let line = json!({"jsonrpc": "2.0", "method": "share.push", "params": push});
                    if frames.send(Frame::Value(line)).is_err() {
                        return;
                    }
                    last = Some(push);
                }
                let paused = agents::keychain::paused();
                loop {
                    let event = tokio::select! {
                        () = frames.closed() => return,
                        () = agents::keychain::wait_while_paused(), if paused => break,
                        event = events.next_published() => event,
                    };
                    let Some(event) = event else { return };
                    if event.event().is_ok_and(|event| moves_rows(&event.data)) {
                        break;
                    }
                }
            }
        });
    }

    #[expect(clippy::disallowed_methods, reason = "LN11662 exception")]
    async fn snapshot_push(&self, workstream: &str) -> Result<crate::share::guest::Push, RpcError> {
        let rail = self.rail().await?;
        let name = rail
            .iter()
            .find(|node| node.id == workstream)
            .map(|node| node.name.clone())
            .unwrap_or_default();
        let agents = rail
            .iter()
            .filter(|node| node.agent().is_some())
            .filter(|node| node.ancestors(&rail).any(|up| up.id == workstream))
            .filter_map(|node| {
                Some(GuestAgent {
                    name: node.name.clone(),
                    status: node.status()?.kind,
                    login: String::new(),
                    mac: String::new(),
                })
            })
            .collect();
        let pads = self
            .pads
            .list_all()?
            .into_iter()
            .filter(|pad| pad.home.as_deref() == Some(workstream))
            .map(|pad| rpc::reply(&contracts::pad::PadRow::from(pad)))
            .collect::<Result<Vec<_>, _>>()?;
        let todos = self
            .todos
            .list_all()?
            .into_iter()
            .filter(|todo| todo.home.as_deref() == Some(workstream))
            .map(|todo| rpc::reply(&todo))
            .collect::<Result<Vec<_>, _>>()?;
        let owner = match self.share.get() {
            Some(share) => {
                let share = Arc::clone(share);
                tokio::task::spawn_blocking(move || share.owner_login())
                    .await
                    .unwrap_or_default()
            }
            None => String::new(),
        };
        Ok(crate::share::guest::Push {
            snapshot: ShareSnapshot {
                workstream: workstream.to_owned(),
                name,
                owner,
                agents,
            },
            pads,
            todos,
        })
    }
}

fn moves_rows(data: &EventData) -> bool {
    matches!(
        data,
        EventData::TodoCreated(_)
            | EventData::TodoUpdated(_)
            | EventData::TodoRestored(_)
            | EventData::TodoUnblocked(_)
            | EventData::TodoCommented(_)
            | EventData::TodoCommentsRead(_)
            | EventData::TodoRefAdded(_)
            | EventData::TodoRefRemoved(_)
            | EventData::PadChanged(_)
            | EventData::PadDeleted(_)
            | EventData::PadRenamed { .. }
            | EventData::RailChanged
            | EventData::AgentStatus(_)
    )
}
