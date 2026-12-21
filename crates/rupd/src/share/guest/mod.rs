//! SH18, SH19, SH47: the Guest's side of a shared Workstream. One Link to the owner's Mac carries the
//! Guest's calls and the owner's pushes; the copy is whatever the last push said. An ended Link or
//! an unanswered call fails the edit with its cause: nothing queues, polls or refreshes on a read.

use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering};
use std::time::Duration;

use contracts::share::{KnockChallenge, ShareSnapshot};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::sync::{mpsc, oneshot};

use super::NAMESPACE;
use crate::bridge::{self, Link};

pub mod open;
#[cfg(test)]
mod tests;

/// The programs the Guest's Daemon runs; a test names fakes.
#[derive(Clone, Debug)]
pub struct Tools {
    pub tailcat: PathBuf,
    pub ssh_keygen: PathBuf,
    pub ssh_add: PathBuf,
    pub gh: PathBuf,
    pub step: Duration,
    pub dial: Duration,
}

fn bundled(name: &str) -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|exe| Some(exe.parent()?.join(name)))
        .filter(|path| path.is_file())
        .unwrap_or_else(|| name.into())
}

impl Default for Tools {
    fn default() -> Self {
        Self {
            tailcat: bundled("tailcat"),
            ssh_keygen: "ssh-keygen".into(),
            ssh_add: "ssh-add".into(),
            gh: "gh".into(),
            step: Duration::from_secs(10),
            dial: Duration::from_secs(60),
        }
    }
}

/// What the owner's Daemon pushes: the shared Workstream's rows, Pads and Todos.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Push {
    pub snapshot: ShareSnapshot,
    pub pads: Vec<Value>,
    pub todos: Vec<Value>,
}

/// The last push and when it arrived, in milliseconds since the Unix epoch on this Mac's clock.
#[derive(Clone, Debug, PartialEq)]
pub struct Copy {
    pub push: Push,
    pub at: i64,
}

impl Copy {
    /// P17 rule 3: how long the copy has stood.
    pub fn age_ms(&self, now: i64) -> i64 {
        (now - self.at).max(0)
    }
}

#[derive(Debug, thiserror::Error)]
pub enum EditError {
    #[error("{0}'s Mac is unreachable (asleep or offline)")]
    Unreachable(String),
    #[error("{0}")]
    Refused(String),
}

pub const ANSWER_WAIT: Duration = Duration::from_secs(10);

pub const RUN_BY: Duration = Duration::from_secs(5);

type Pending = Arc<Mutex<HashMap<u64, oneshot::Sender<Result<Value, String>>>>>;
type Clock = Arc<dyn Fn() -> i64 + Send + Sync>;

/// One Guest's Link to the owner's Mac for one shared Workstream.
pub struct Shared {
    owner: Arc<Mutex<String>>,
    copy: Arc<Mutex<Option<Copy>>>,
    out: mpsc::UnboundedSender<String>,
    pending: Pending,
    up: Arc<AtomicBool>,
    next: AtomicU64,
    clock: Clock,
    offset: Arc<AtomicI64>,
    _hold: Arc<Mutex<Option<Box<dyn Send>>>>,
}

impl Shared {
    /// Serves `link` until it ends. `clock` reads this Mac's time for the copy's age.
    pub fn serve(link: Link, owner: &str, clock: impl Fn() -> i64 + Send + Sync + 'static) -> Self {
        let Link { read, write, hold } = link;
        let clock: Clock = Arc::new(clock);
        let task_clock = Arc::clone(&clock);
        let offset = Arc::new(AtomicI64::new(0));
        let task_offset = Arc::clone(&offset);
        let copy = Arc::new(Mutex::new(None));
        let pending = Pending::default();
        let up = Arc::new(AtomicBool::new(true));
        let (out, mut frames) = mpsc::unbounded_channel::<String>();
        let writer_up = Arc::clone(&up);
        tokio::spawn(async move {
            let mut write = write;
            while let Some(line) = frames.recv().await {
                if write.write_all(line.as_bytes()).await.is_err() || write.flush().await.is_err() {
                    break;
                }
            }
            writer_up.store(false, Ordering::SeqCst);
        });
        let owner = Arc::new(Mutex::new(owner.to_owned()));
        let (task_copy, task_pending, task_up, task_owner) = (
            Arc::clone(&copy),
            Arc::clone(&pending),
            Arc::clone(&up),
            Arc::clone(&owner),
        );
        let child = Arc::new(Mutex::new(Some(hold)));
        let task_child = Arc::clone(&child);
        tokio::spawn(async move {
            let mut lines = BufReader::new(read).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                let Ok(frame) = serde_json::from_str::<Value>(&line) else {
                    continue;
                };
                if frame.get("method").and_then(Value::as_str) == Some("share.push") {
                    if let Ok(push) = serde_json::from_value::<Push>(
                        frame.get("params").cloned().unwrap_or_default(),
                    ) {
                        if !push.snapshot.owner.is_empty() {
                            task_owner.lock().clone_from(&push.snapshot.owner);
                        }
                        *task_copy.lock() = Some(Copy {
                            push,
                            at: task_clock(),
                        });
                    }
                } else if let Some(id) = frame.get("id").and_then(Value::as_u64) {
                    if let Some(at) = frame.get("at").and_then(Value::as_i64) {
                        task_offset.store(at.saturating_sub(task_clock()), Ordering::SeqCst);
                    }
                    let answer = match frame.get("error") {
                        Some(error) => Err(error
                            .get("message")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_owned()),
                        None => Ok(frame.get("result").cloned().unwrap_or_default()),
                    };
                    if let Some(to) = task_pending.lock().remove(&id) {
                        let _ = to.send(answer);
                    }
                }
            }
            task_up.store(false, Ordering::SeqCst);
            task_pending.lock().clear();
            task_child.lock().take();
        });
        Self {
            owner: owner.to_owned(),
            copy,
            out,
            pending,
            up,
            next: AtomicU64::new(1),
            clock,
            offset,
            _hold: child,
        }
    }

    /// Whether the Link to the owner's Mac is up.
    pub fn is_up(&self) -> bool {
        self.up.load(Ordering::SeqCst)
    }

    /// The copy as last pushed; it does not ask the owner.
    pub fn copy(&self) -> Option<Copy> {
        self.copy.lock().clone()
    }

    /// One call on the owner's Daemon, run by its `deadline` or never; the edit never queues.
    pub async fn call(&self, method: &str, params: Value) -> Result<Value, EditError> {
        let unreachable = || EditError::Unreachable(self.owner.lock().clone());
        if !self.up.load(Ordering::SeqCst) {
            return Err(unreachable());
        }
        let id = self.next.fetch_add(1, Ordering::SeqCst);
        let (to, answer) = oneshot::channel();
        self.pending.lock().insert(id, to);
        if !self.up.load(Ordering::SeqCst) {
            self.pending.lock().remove(&id);
            return Err(unreachable());
        }
        let deadline = (self.clock)()
            .saturating_add(self.offset.load(Ordering::SeqCst))
            .saturating_add(i64::try_from(RUN_BY.as_millis()).unwrap_or(i64::MAX));
        let request = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params,
            "deadline": deadline,
        });
        if self.out.send(format!("{request}\n")).is_err() {
            self.pending.lock().remove(&id);
            return Err(unreachable());
        }
        match tokio::time::timeout(ANSWER_WAIT, answer).await {
            Ok(Ok(Ok(value))) => Ok(value),
            Ok(Ok(Err(message))) => Err(EditError::Refused(message)),
            Ok(Err(_)) => Err(unreachable()),
            Err(_) => {
                self.pending.lock().remove(&id);
                Err(unreachable())
            }
        }
    }

    /// Knocks, signs the owner's nonce with the key in ssh-agent whose public half is `pubkey`, and
    /// proves `login`. `message_for` builds the signed bytes from the challenge.
    pub async fn knock(
        &self,
        tools: &Tools,
        link: &str,
        nodekey: &str,
        login: &str,
        pubkey: &Path,
        message_for: impl FnOnce(&KnockChallenge) -> Vec<u8>,
    ) -> Result<Value, EditError> {
        let challenge = self
            .call("share.knock", json!({"link": link, "nodekey": nodekey}))
            .await?;
        let challenge: KnockChallenge =
            serde_json::from_value(challenge).map_err(|e| EditError::Refused(e.to_string()))?;
        let signature = sign(tools, pubkey, &message_for(&challenge))
            .await
            .map_err(|e| EditError::Refused(format!("ssh-keygen could not sign: {e}")))?;
        self.call(
            "share.prove",
            json!({"knock": challenge.knock, "login": login, "signature": signature}),
        )
        .await
    }
}

/// `ssh-keygen -Y sign -n roundup-knock@1` with the agent holding the key `pubkey` names.
async fn sign(tools: &Tools, pubkey: &Path, message: &[u8]) -> io::Result<String> {
    let mut child = rpc::busy::async_command(&tools.ssh_keygen)
        .args(["-Y", "sign", "-n", NAMESPACE, "-f"])
        .arg(pubkey)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true)
        .spawn()?;
    let mut stdin = child.stdin.take().ok_or(io::ErrorKind::BrokenPipe)?;
    stdin.write_all(message).await?;
    drop(stdin);
    let done = child.wait_with_output().await?;
    if !done.status.success() {
        return Err(io::Error::other("ssh-keygen refused"));
    }
    String::from_utf8(done.stdout).map_err(io::Error::other)
}

/// The Tailcat client key of one shared Workstream, made once by `tailcat genkey --client` and kept
/// so the Guest reconnects as the same node. Returns its path and the node key it names.
pub async fn client_key(
    tools: &Tools,
    dir: &Path,
    workstream: &str,
) -> io::Result<(PathBuf, String)> {
    let path = dir.join(format!("{workstream}.tailcat-client"));
    let node = path.with_extension("node");
    if let (true, Ok(nodekey)) = (path.exists(), std::fs::read_to_string(&node)) {
        return Ok((path, nodekey.trim().to_owned()));
    }
    let made = rpc::busy::async_command(&tools.tailcat)
        .args(["genkey", "--client", "--key"])
        .arg(&path)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .output()
        .await
        .map_err(|e| io::Error::new(e.kind(), format!("{}: {e}", tools.tailcat.display())))?;
    if !made.status.success() {
        let stderr = String::from_utf8_lossy(&made.stderr);
        let last = stderr.lines().rev().find(|l| !l.trim().is_empty());
        return Err(io::Error::other(match last {
            Some(line) => format!("tailcat genkey failed: {}", line.trim()),
            None => "tailcat genkey failed".to_owned(),
        }));
    }
    let nodekey = String::from_utf8_lossy(&made.stdout).trim().to_owned();
    std::fs::write(&node, &nodekey)?;
    Ok((path, nodekey))
}

/// Dials the owner's `address` with the Workstream's client key and serves the Link; returns the
/// Guest's side and the node key the owner binds the knock to.
pub async fn join(
    tools: &Tools,
    address: &str,
    dir: &Path,
    workstream: &str,
    owner: &str,
    clock: impl Fn() -> i64 + Send + Sync + 'static,
) -> io::Result<(Shared, String, bridge::Stderr)> {
    let (key, nodekey) = client_key(tools, dir, workstream).await?;
    let (link, stderr) = bridge::tailcat(&tools.tailcat, address, &key).await?;
    Ok((Shared::serve(link, owner, clock), nodekey, stderr))
}
