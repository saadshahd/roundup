//! SH18: a Guest's Knock on their own Mac. `share.open` finds the GitHub login and an ssh key
//! GitHub lists, dials the Share link, proves the login and then asks the owner's Mac to join
//! until it answers; `share.withdraw` ends a Knock that still waits.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use contracts::share::{OpenKnock, OpenState, ShareCopy, ShareSnapshot};
use parking_lot::Mutex;
use serde_json::json;
use tokio::task::JoinHandle;

use super::{EditError, Shared, Tools, join};
use crate::bridge;
use crate::share::{message, words};

const ASK_EVERY: Duration = Duration::from_secs(2);

struct Entry {
    knock: Arc<Mutex<OpenKnock>>,
    shared: Arc<Mutex<Option<Arc<Shared>>>>,
    task: JoinHandle<()>,
    told: bool,
}

/// The Knocks this Mac opened, by Share link.
pub struct Opened {
    tools: Tools,
    clock: fn() -> i64,
    entries: Mutex<HashMap<String, Entry>>,
}

impl Default for Opened {
    fn default() -> Self {
        Self::new(Tools::default(), provenance::now_ms)
    }
}

/// A Share link is the owner's Tailcat address, then `/`, then the link id.
fn split(link: &str) -> Option<(&str, &str)> {
    let (address, id) = link.rsplit_once('/')?;
    let safe = !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric());
    (safe && !address.is_empty()).then_some((address, id))
}

fn failed(knock: &Mutex<OpenKnock>, cause: impl ToString) {
    let mut knock = knock.lock();
    knock.state = OpenState::Failed;
    knock.cause = Some(cause.to_string());
}

async fn run(program: &Path, args: &[&str], limit: Duration, step: &str) -> Result<String, String> {
    let child = rpc::busy::async_command(program)
        .args(args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| format!("{step}: {e}"))?;
    let out = tokio::time::timeout(limit, child.wait_with_output())
        .await
        .map_err(|_| format!("{step} did not answer within {} seconds", limit.as_secs()))?
        .map_err(|e| format!("{step}: {e}"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(err.lines().next().unwrap_or("failed").to_owned());
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// The ed25519 key in ssh-agent that GitHub lists for the signed-in `gh` user, and that login.
async fn identity(tools: &Tools) -> Result<(String, String), String> {
    let limit = tools.step;
    let login = run(
        &tools.gh,
        &["api", "user", "--jq", ".login"],
        limit,
        "the gh login",
    )
    .await?
    .trim()
    .to_owned();
    let listed = run(
        &tools.gh,
        &["api", "user/keys", "--jq", ".[].key"],
        limit,
        "the gh key list",
    )
    .await?;
    let offered = run(&tools.ssh_add, &["-L"], limit, "ssh-add -L")
        .await
        .map_err(|e| format!("ssh-agent holds no key: {e}"))?;
    let body = |line: &str| {
        let mut parts = line.split_whitespace();
        (parts.next() == Some("ssh-ed25519")).then(|| parts.next().map(str::to_owned))?
    };
    let listed: Vec<String> = listed.lines().filter_map(body).collect();
    offered
        .lines()
        .filter_map(body)
        .find(|key| listed.contains(key))
        .map(|key| (login, key))
        .ok_or_else(|| "no ed25519 key in ssh-agent is listed on your GitHub account".to_owned())
}

impl Opened {
    pub fn new(tools: Tools, clock: fn() -> i64) -> Self {
        Self {
            tools,
            clock,
            entries: Mutex::default(),
        }
    }

    /// `share.open`: the Knock through `link`, started when this Mac has none that goes on.
    pub fn open(&self, dir: &Path, link: &str) -> Result<OpenKnock, String> {
        let (address, id) = split(link).ok_or("not a Share link")?;
        let mut entries = self.entries.lock();
        if let Some(entry) = entries.get_mut(link) {
            let knock = entry.knock.lock().clone();
            if matches!(
                knock.state,
                OpenState::Proving | OpenState::Waiting | OpenState::Accepted
            ) || !std::mem::replace(&mut entry.told, true)
            {
                return Ok(knock);
            }
            entry.task.abort();
        }
        let knock = Arc::new(Mutex::new(OpenKnock {
            link: link.to_owned(),
            key: None,
            words: None,
            state: OpenState::Proving,
            cause: None,
        }));
        let shared = Arc::new(Mutex::new(None));
        let task = tokio::spawn(go(
            self.tools.clone(),
            self.clock,
            dir.to_owned(),
            address.to_owned(),
            id.to_owned(),
            Arc::clone(&knock),
            Arc::clone(&shared),
        ));
        let answer = knock.lock().clone();
        entries.insert(
            link.to_owned(),
            Entry {
                knock,
                shared,
                task,
                told: false,
            },
        );
        Ok(answer)
    }

    /// `share.withdraw`: ends a Knock that has not been decided; a decided one answers as it stands.
    pub fn withdraw(&self, link: &str) -> Result<OpenKnock, String> {
        let mut entries = self.entries.lock();
        let entry = entries.get_mut(link).ok_or("no Knock through this link")?;
        entry.told = true;
        let mut knock = entry.knock.lock();
        if matches!(knock.state, OpenState::Proving | OpenState::Waiting) {
            entry.task.abort();
            entry.shared.lock().take();
            knock.state = OpenState::Cancelled;
            knock.cause = Some("cancelled on this Mac".to_owned());
        }
        Ok(knock.clone())
    }

    /// `share.edit`: the Guest's call on the owner's Daemon, which names the Guest by login on
    /// every record it writes. A Link that ended fails it with "<owner>'s Mac is unreachable
    /// (asleep or offline)"; nothing queues.
    pub async fn edit(
        &self,
        link: &str,
        method: &str,
        params: serde_json::Value,
    ) -> Result<serde_json::Value, rpc::RpcError> {
        if !EDITS.contains(&method) {
            return Err(rpc::RpcError::method_not_found(method));
        }
        let shared = {
            let entries = self.entries.lock();
            let entry = entries
                .get(link)
                .ok_or_else(|| rpc::RpcError::not_found("no Knock through this link"))?;
            entry.shared.lock().clone()
        };
        let shared = shared.ok_or_else(|| rpc::RpcError::not_found("not joined yet"))?;
        shared
            .call(method, params)
            .await
            .map_err(|cause| match cause {
                EditError::Unreachable(_) => {
                    rpc::RpcError::new(rpc::code::INTERNAL, cause.to_string())
                }
                EditError::Refused(message) => {
                    rpc::RpcError::new(rpc::code::INVALID_PARAMS, message)
                }
            })
    }

    /// `share.copy`: the joined Guest's copy as last pushed; it asks nobody.
    pub fn copy(&self, link: &str) -> Result<ShareCopy, String> {
        let entries = self.entries.lock();
        let entry = entries.get(link).ok_or("no Knock through this link")?;
        let shared = entry.shared.lock().clone().ok_or("not joined yet")?;
        let copy = shared.copy().ok_or("the owner has not pushed yet")?;
        Ok(ShareCopy {
            snapshot: copy.push.snapshot,
            at: copy.at,
            up: shared.is_up(),
        })
    }
}

const EDITS: [&str; 15] = [
    "board.read",
    "board.edit",
    "message.send",
    "pad.append",
    "pad.appendSection",
    "pad.write",
    "todo.comment",
    "todo.complete",
    "todo.create",
    "todo.reopen",
    "todo.update",
    "pad.list",
    "pad.read",
    "todo.get",
    "todo.list",
];

async fn go(
    tools: Tools,
    clock: fn() -> i64,
    dir: PathBuf,
    address: String,
    id: String,
    knock: Arc<Mutex<OpenKnock>>,
    offered: Arc<Mutex<Option<Arc<Shared>>>>,
) {
    let (login, key) = match identity(&tools).await {
        Ok(found) => found,
        Err(cause) => return failed(&knock, cause),
    };
    knock.lock().key = Some(key.clone());
    let pubkey = dir.join(format!("{id}.pub"));
    if let Err(cause) = std::fs::write(&pubkey, format!("ssh-ed25519 {key}\n")) {
        return failed(&knock, cause);
    }
    let dialled = tokio::time::timeout(
        tools.dial,
        dial(&tools, &address, &dir, &id, clock, &login, &pubkey),
    )
    .await;
    let (shared, workstream, words) = match dialled {
        Ok(Ok(proved)) => proved,
        Ok(Err(cause)) => return failed(&knock, cause),
        Err(_) => {
            return failed(
                &knock,
                format!(
                    "the owner's Mac is unreachable: no answer within {} seconds",
                    tools.dial.as_secs()
                ),
            );
        }
    };
    {
        let mut knock = knock.lock();
        knock.words = Some(words);
        knock.state = OpenState::Waiting;
    }
    *offered.lock() = Some(Arc::clone(&shared));
    let mut ticks = tokio::time::interval(ASK_EVERY);
    loop {
        ticks.tick().await;
        match shared
            .call(
                "share.join",
                json!({"workstream": workstream, "login": login}),
            )
            .await
        {
            Ok(snapshot) => {
                let joined = serde_json::from_value::<ShareSnapshot>(snapshot).is_ok();
                let mut knock = knock.lock();
                knock.state = OpenState::Accepted;
                knock.cause = (!joined).then(|| "the owner sent no rows yet".to_owned());
                return;
            }
            Err(EditError::Refused(cause)) if cause.to_lowercase().contains("denied") => {
                let mut knock = knock.lock();
                knock.state = OpenState::Denied;
                knock.cause = Some(cause);
                return;
            }
            Err(EditError::Refused(cause)) => knock.lock().cause = Some(cause),
            Err(cause) => return failed(&knock, cause),
        }
    }
}

async fn dial_cause(cause: Option<EditError>, stderr: &bridge::Stderr) -> String {
    let cause = cause.map_or_else(String::new, |e| e.to_string());
    match stderr.last().await.as_deref() {
        Some(line) => format!("{cause}: {line}"),
        None => cause,
    }
}

async fn dial(
    tools: &Tools,
    address: &str,
    dir: &Path,
    id: &str,
    clock: fn() -> i64,
    login: &str,
    pubkey: &Path,
) -> Result<(Arc<Shared>, String, Vec<String>), String> {
    let (shared, nodekey, stderr) = join(tools, address, dir, id, "The owner", clock)
        .await
        .map_err(|cause| format!("could not reach the owner's Mac: {cause}"))?;
    let shared = Arc::new(shared);
    let said = Arc::new(Mutex::new(None::<(String, Vec<String>)>));
    let note = Arc::clone(&said);
    let (link, guest, login_for) = (id.to_owned(), nodekey.clone(), login.to_owned());
    let proved = shared
        .knock(tools, id, &nodekey, login, pubkey, move |c| {
            let bytes = message(
                &c.workstream,
                &link,
                &c.owner_key,
                &guest,
                &login_for,
                &c.nonce,
            );
            *note.lock() = Some((c.workstream.clone(), words::of(&bytes)));
            bytes
        })
        .await;
    let Some((workstream, words)) = said.lock().take() else {
        return Err(dial_cause(proved.err(), &stderr).await);
    };
    if let Err(cause) = proved {
        return Err(dial_cause(Some(cause), &stderr).await);
    }
    Ok((shared, workstream, words))
}

#[cfg(test)]
mod tests;
