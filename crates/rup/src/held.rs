use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use contracts::feedback::{Failed, HeldCall};
use contracts::{Actor, ActorKind};

const FILE: &str = "held-calls.json";
const KEEP: usize = 200;
const HAND_OVER: Duration = Duration::from_secs(2);

fn path(socket: &Path) -> PathBuf {
    socket.with_file_name(FILE)
}

fn read(path: &Path) -> Vec<HeldCall> {
    std::fs::read(path)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

/// AF13: an Agent's call that found no Daemon waits on disk beside the socket; the call's own outcome is untouched.
pub fn hold(socket: &Path, actor: &Actor, tool: &str, input: &str) {
    if actor.kind != ActorKind::Agent {
        return;
    }
    let path = path(socket);
    let mut calls = read(&path);
    calls.push(HeldCall {
        time: SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |since| u64::try_from(since.as_millis()).unwrap_or(0)),
        agent: actor.id.clone(),
        tool: tool.to_owned(),
        error: "no Daemon".to_owned(),
        input: input.to_owned(),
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

/// AF13: the held calls go to a Daemon that answered; the file goes only after it answers, and any failure keeps it.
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
