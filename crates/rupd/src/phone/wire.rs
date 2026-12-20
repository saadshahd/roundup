//! What the Daemon gives the phone server: its Terminals' output, and its Status events.

use std::sync::Arc;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use contracts::EventData;
use rpc::Bus;
use serde_json::json;
use terminal::{Output, Terminals};

use super::desk::{Hidden, Seam};
use super::hub::{Encode, Hub, Out, Source};
use super::peers::Peers;
use super::{Aborting, Feed};

/// Server-sent events, which a phone's page reads with the platform's `EventSource`.
pub(super) struct Frames;

impl Encode for Frames {
    fn list(&self, change: &serde_json::Value) -> Vec<u8> {
        format!("event: list\ndata: {change}\n\n").into_bytes()
    }

    fn output(&self, terminal: &str, bytes: &[u8]) -> Vec<u8> {
        let data = json!({"id": terminal, "data": STANDARD.encode(bytes)});
        format!("event: output\ndata: {data}\n\n").into_bytes()
    }
}

/// The Terminals of this Daemon, then those of the other Daemons of the Mac.
pub(super) struct Output14(pub(super) Arc<Terminals>, pub(super) Arc<Peers>);

impl Source for Output14 {
    fn open(&self, terminal: &str, out: Out) -> Option<Box<dyn Send>> {
        let Ok(mut stream) = self.0.subscribe_output(terminal) else {
            return Some(Box::new(self.1.stream(terminal, out)));
        };
        Some(Box::new(Aborting(tokio::spawn(async move {
            while let Some(output) = stream.next().await {
                if let Output::Bytes { offset, bytes } = output {
                    out(offset, &bytes);
                }
            }
        }))))
    }
}

/// An Agent's Status, told to the phones connected while the server is on.
/// A node hidden from phones is never told.
pub(super) fn status_feed(bus: Bus, hidden: Hidden) -> Feed {
    Arc::new(move |hub: Arc<Hub>| {
        let mut events = bus.subscribe();
        let hidden = Arc::clone(&hidden);
        Aborting(tokio::spawn(async move {
            while let Ok(event) = events.recv().await {
                if let EventData::AgentStatus(status) = event.data
                    && hub.has_phones()
                    && !hidden(&status.id)
                {
                    hub.list_changed(&json!({"id": status.id, "status": status.status}));
                }
            }
        }))
    })
}

/// The Daemon's own Rail, Terminals and Agents, which the Phone page reads and acts through.
pub(crate) struct Live {
    pub(crate) rail: Arc<dyn agents::RailRead>,
    pub(crate) terminals: Arc<Terminals>,
    pub(crate) agents: Option<Arc<dyn rpc::Module>>,
    pub(crate) bus: Bus,
    pub(crate) touches: Arc<provenance::Touches>,
    pub(crate) project: std::path::PathBuf,
}

#[async_trait::async_trait]
impl Seam for Live {
    async fn tree(&self) -> Result<Vec<contracts::agent::RailNode>, rpc::RpcError> {
        self.rail.tree()
    }

    async fn write(&self, terminal: &str, bytes: &[u8]) -> Result<(), rpc::RpcError> {
        self.terminals.write_user(terminal, bytes).await
    }

    async fn size(&self, terminal: &str) -> Result<(u16, u16), rpc::RpcError> {
        let snapshot = self.terminals.snapshot(terminal)?;
        Ok((snapshot.cols, snapshot.rows))
    }

    async fn snapshot(
        &self,
        terminal: &str,
    ) -> Result<contracts::terminal::Snapshot, rpc::RpcError> {
        self.terminals.snapshot(terminal)
    }

    async fn resize(&self, terminal: &str, cols: u16, rows: u16) -> Result<(), rpc::RpcError> {
        self.terminals.resize(terminal, cols, rows).await
    }

    async fn start(&self, prompt: &str) -> Result<contracts::agent::RailNode, rpc::RpcError> {
        let agents = self
            .agents
            .as_ref()
            .ok_or_else(|| rpc::RpcError::internal("agent module is not registered"))?;
        let ctx = rpc::Ctx {
            actor: contracts::Actor::user(),
            bus: self.bus.clone(),
            touches: Arc::clone(&self.touches),
        };
        let params = json!({"cwd": self.project, "prompt": prompt});
        let node = agents.call(&ctx, "agent.spawn", params).await?;
        serde_json::from_value(node).map_err(rpc::RpcError::internal)
    }
}
