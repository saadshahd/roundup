use std::path::PathBuf;
use std::sync::Arc;

use async_trait::async_trait;
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use contracts::EventData;
use rpc::Bus;
use serde_json::json;
use terminal::{Output, Terminals, ViewStream};

use super::desk::{Hidden, Seam};
use super::hub::{Encode, Hub, Out, Source, View};
use super::peers::Peers;
use super::{Aborting, Feed};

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

pub(super) struct Output14(
    pub(super) Arc<Terminals>,
    pub(super) Arc<Peers>,
    pub(super) PathBuf,
);

#[async_trait]
impl View for ViewStream {
    async fn next(&mut self) -> Option<Arc<[u8]>> {
        loop {
            if let Output::Bytes { bytes, .. } = ViewStream::next(self).await? {
                return Some(bytes);
            }
        }
    }
}

impl Source for Output14 {
    fn has_views(&self) -> bool {
        self.2.exists()
    }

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

pub(crate) struct Live {
    pub(crate) rail: Arc<dyn agents::RailRead>,
    pub(crate) terminals: Arc<Terminals>,
    pub(crate) agents: Option<Arc<dyn rpc::Module>>,
    pub(crate) bus: Bus,
    pub(crate) touches: Arc<provenance::Touches>,
    pub(crate) project: PathBuf,
}

#[async_trait]
impl Seam for Live {
    async fn view(&self, terminal: &str) -> Result<Box<dyn View>, rpc::RpcError> {
        Ok(Box::new(self.terminals.subscribe_view(terminal, None)?))
    }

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
