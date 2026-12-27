use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use async_trait::async_trait;
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use contracts::agent::RailNode;
use rpc::{BinaryFrame, OutputFrame, RpcError};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::Aborting;
use super::desk::{Others, Project, Seam};
use super::hidden::Flags;
use super::hub::{Out, View};

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Entry {
    pub(crate) project: String,
    pub(crate) cwd: PathBuf,
    pub(crate) socket: PathBuf,
    pub(crate) hidden: PathBuf,
}

pub(crate) struct Peers {
    dir: PathBuf,
    own: Option<Entry>,
}

impl Peers {
    pub(crate) fn new(dir: &Path, own: Option<Entry>) -> Arc<Self> {
        Arc::new(Self {
            dir: dir.join("peers"),
            own,
        })
    }

    fn file(&self, socket: &Path) -> PathBuf {
        let name = hex::encode(socket.as_os_str().as_encoded_bytes());
        self.dir.join(format!("{name}.json"))
    }

    pub(crate) fn register(&self) -> io::Result<()> {
        let Some(own) = &self.own else { return Ok(()) };
        std::fs::create_dir_all(&self.dir)?;
        for (file, entry, _) in self.listed() {
            if entry.cwd == own.cwd && entry.socket != own.socket {
                let _ = std::fs::remove_file(file);
            }
        }
        std::fs::write(self.file(&own.socket), serde_json::to_vec(own)?)
    }

    fn listed(&self) -> Vec<(PathBuf, Entry, SystemTime)> {
        let Ok(files) = std::fs::read_dir(&self.dir) else {
            return Vec::new();
        };
        files
            .flatten()
            .filter_map(|file| {
                let path = file.path();
                let entry = serde_json::from_slice(&std::fs::read(&path).ok()?).ok()?;
                let written = file.metadata().ok()?.modified().ok()?;
                Some((path, entry, written))
            })
            .collect()
    }

    fn others(&self) -> Vec<(PathBuf, Entry)> {
        let mut listed = self.listed();
        listed.sort_by_key(|(_, _, written)| std::cmp::Reverse(*written));
        let mut found: Vec<(PathBuf, Entry)> = Vec::new();
        for (file, entry, _) in listed {
            let own = self.own.as_ref().is_some_and(|own| own.cwd == entry.cwd);
            if !own && found.iter().all(|(_, seen)| seen.cwd != entry.cwd) {
                found.push((file, entry));
            }
        }
        found.sort_by(|a, b| a.1.project.cmp(&b.1.project));
        found
    }

    pub(crate) fn stream(&self, terminal: &str, out: Out) -> Aborting {
        let (terminal, others) = (terminal.to_owned(), self.others());
        Aborting(tokio::spawn(async move {
            for (_, entry) in others {
                let Ok(mut client) = rpc::Client::connect(&entry.socket).await else {
                    continue;
                };
                let Some(mut frames) = client.take_output() else {
                    continue;
                };
                if client
                    .request("terminal.output", json!({"id": terminal}))
                    .await
                    .is_err()
                {
                    continue;
                }
                while let Ok(frame) = frames.recv().await {
                    if let OutputFrame::Bytes(event) = frame
                        && let Ok(bytes) = STANDARD.decode(event.data)
                    {
                        out(event.offset, &bytes);
                    }
                }
                return;
            }
        }))
    }
}

struct ElsewhereView {
    _client: rpc::Client,
    frames: tokio::sync::mpsc::Receiver<BinaryFrame>,
}

#[async_trait]
impl View for ElsewhereView {
    async fn next(&mut self) -> Option<Arc<[u8]>> {
        loop {
            if let BinaryFrame::Bytes(chunk) = self.frames.recv().await? {
                return Some(chunk.bytes.into());
            }
        }
    }
}

impl Drop for Peers {
    fn drop(&mut self) {
        if let Some(own) = &self.own {
            let _ = std::fs::remove_file(self.file(&own.socket));
        }
    }
}

impl Others for Peers {
    fn projects(&self) -> Vec<Project> {
        self.others()
            .into_iter()
            .map(|(file, entry)| Project {
                name: entry.project.clone(),
                seam: Arc::new(Elsewhere { file, entry }),
            })
            .collect()
    }
}

struct Elsewhere {
    entry: Entry,
    file: PathBuf,
}

impl Elsewhere {
    async fn call<T: serde::de::DeserializeOwned>(
        &self,
        method: &str,
        params: Value,
    ) -> Result<T, RpcError> {
        let client = match rpc::Client::connect(&self.entry.socket).await {
            Ok(client) => client,
            Err(err) => {
                let _ = std::fs::remove_file(&self.file);
                return Err(RpcError::internal(err));
            }
        };
        let value = client.request(method, params).await?;
        serde_json::from_value(value).map_err(RpcError::internal)
    }
}

#[async_trait]
impl Seam for Elsewhere {
    async fn view(&self, terminal: &str) -> Result<Box<dyn View>, RpcError> {
        let mut client = rpc::Client::connect(&self.entry.socket)
            .await
            .map_err(RpcError::internal)?;
        let frames = client
            .take_binary_output()
            .ok_or_else(|| RpcError::internal("the connection carries no output"))?;
        let select = json!({"id": terminal, "binary": true, "view": true});
        client.request("terminal.output", select).await?;
        Ok(Box::new(ElsewhereView {
            _client: client,
            frames,
        }))
    }

    async fn tree(&self) -> Result<Vec<RailNode>, RpcError> {
        let tree: Vec<RailNode> = self.call("rail.tree", Value::Null).await?;
        let flags = Flags::open(&self.entry.hidden);
        Ok(tree
            .iter()
            .filter(|node| !flags.covers(&tree, &node.id))
            .cloned()
            .collect())
    }

    async fn write(&self, terminal: &str, bytes: &[u8]) -> Result<(), RpcError> {
        let params = json!({"id": terminal, "data": STANDARD.encode(bytes)});
        self.call::<Value>("terminal.write", params).await?;
        Ok(())
    }

    async fn size(&self, terminal: &str) -> Result<(u16, u16), RpcError> {
        let snapshot: contracts::terminal::Snapshot = self
            .call("terminal.snapshot", json!({"id": terminal}))
            .await?;
        Ok((snapshot.cols, snapshot.rows))
    }

    async fn snapshot(&self, terminal: &str) -> Result<contracts::terminal::Snapshot, RpcError> {
        self.call("terminal.snapshot", json!({"id": terminal}))
            .await
    }

    async fn resize(&self, terminal: &str, cols: u16, rows: u16) -> Result<(), RpcError> {
        let params = json!({"id": terminal, "cols": cols, "rows": rows});
        self.call::<Value>("terminal.resize", params).await?;
        Ok(())
    }

    async fn start(&self, prompt: &str) -> Result<RailNode, RpcError> {
        let params = json!({"cwd": self.entry.cwd, "prompt": prompt});
        self.call("agent.spawn", params).await
    }
}
