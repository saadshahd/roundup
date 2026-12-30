use std::path::{Path, PathBuf};
use std::time::Duration;

use contracts::feedback::{Failed, PendingCall};
use contracts::{Actor, ActorKind};

const FILE: &str = "pending-calls.json";
const KEEP: usize = 200;
const HAND_OVER: Duration = Duration::from_secs(2);

fn path(socket: &Path) -> PathBuf {
    socket.with_file_name(FILE)
}

fn read(path: &Path) -> Vec<PendingCall> {
    std::fs::read(path)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

pub fn hold(socket: &Path, actor: &Actor, tool: &str, input: &str) {
    let cause = if socket.exists() {
        "Daemon not answering"
    } else {
        "socket file missing"
    };
    if actor.kind != ActorKind::Agent {
        return;
    }
    let path = path(socket);
    let mut calls = read(&path);
    calls.push(PendingCall {
        time: u64::try_from(time::OffsetDateTime::now_utc().unix_timestamp_nanos() / 1_000_000)
            .unwrap_or(0),
        agent: actor.id.clone(),
        tool: tool.to_owned(),
        error: format!("no Daemon: {cause} at {}", socket.display()),
        input: input.to_owned(),
        engine: None,
        model: None,
    });
    let excess = calls.len().saturating_sub(KEEP);
    calls.drain(..excess);
    let Ok(bytes) = serde_json::to_vec(&calls) else {
        return;
    };
    let staged = path.with_extension("tmp");
    if std::fs::write(&staged, bytes).is_ok() && std::fs::rename(&staged, &path).is_err() {
        drop(std::fs::remove_file(&staged));
    }
}

pub async fn hand_over(client: &rpc::Client, socket: &Path) {
    let path = path(socket);
    let calls = read(&path);
    if calls.is_empty() {
        return;
    }
    let sent = tokio::time::timeout(
        HAND_OVER,
        client.request("feedback.failed", Failed { calls }),
    )
    .await;
    if matches!(sent, Ok(Ok(_))) {
        drop(std::fs::remove_file(&path));
    }
}
