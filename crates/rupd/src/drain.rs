//! A8473b: the Daemon drains the Spool its hooks wrote. Each Agent's lines apply in `seq` order, one
//! at a time, and an Agent's slow report never holds another's. A line leaves the Spool once the
//! Daemon replied with a result, so a Daemon that does not know the Agent leaves it for its owner; the Mark (MC20) makes a line applied before a crash a no-op when it replays.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use backon::{BackoffBuilder, ExponentialBuilder};
use serde_json::Value;

/// How long the Daemon waits before it looks again at a Spool with Agents' workers running.
const POLL: Duration = Duration::from_millis(100);

/// IC8900c: how long an idle queue goes unread when no filesystem event arrives, to repair a
/// dropped event.
const REPAIR: Duration = Duration::from_secs(30);

const ACTIVE_FOR: Duration = Duration::from_secs(60);

const ACTIVE_POLL: Duration = Duration::from_secs(1);

static SCANS: parking_lot::Mutex<BTreeMap<PathBuf, usize>> =
    parking_lot::Mutex::new(BTreeMap::new());

/// IC8900h: how many times this queue folder was read since the process started.
pub fn scans(queue: &Path) -> usize {
    SCANS.lock().get(queue).copied().unwrap_or(0)
}

/// How long an Agent whose line the Daemon did not accept waits before its next try; each try that
/// moves no line doubles the wait, up to `RETRY_CAP`.
const RETRY: Duration = Duration::from_secs(2);

/// The longest an Agent waits between tries.
const RETRY_CAP: Duration = Duration::from_secs(30);

/// SP8684k: when each Agent whose worker could not finish is next tried. A refusal that may clear
/// (another Project's Daemon owns the Agent, the Rail is starting, the Agent is live yet not in this
/// Daemon's Runs) costs a reply and a Rail read per try, so the wait doubles with every try that moves
/// no line, and a try that moves a line, or one that catches the Agent up, starts it over.
#[derive(Default)]
pub struct Backoff(HashMap<String, (Instant, u32)>);

impl Backoff {
    fn waiting(&self, agent: &str, now: Instant) -> bool {
        self.0.get(agent).is_some_and(|(at, _)| *at > now)
    }

    fn failed(&mut self, agent: String, progressed: bool, now: Instant) {
        let failures = if progressed {
            1
        } else {
            self.0.get(&agent).map_or(1, |(_, failures)| failures + 1)
        };
        let wait = ExponentialBuilder::default()
            .with_min_delay(RETRY)
            .with_factor(2.0)
            .with_max_delay(RETRY_CAP)
            .without_max_times()
            .build()
            .nth(failures as usize - 1)
            .unwrap_or(RETRY_CAP);
        self.0.insert(agent, (now + wait, failures));
    }

    fn caught_up(&mut self, agent: &str) {
        self.0.remove(agent);
    }

    /// The soonest try still ahead; a try already due is started by the pass that finds it.
    fn next_due(&self, now: Instant) -> Option<Instant> {
        self.0
            .values()
            .map(|(at, _)| *at)
            .filter(|at| *at > now)
            .min()
    }
}

/// Apply one Agent's items in order: `Ok` removes an item, and an error reply or no answer leaves
/// it and the Agent's later items for a later pass, since another Project's Daemon may own the
/// Agent; a `not_found` for the Agent itself drops the item when the Agent is over (`over`). The items
/// come from the pass's one read of the queue. Returns how many items left the queue and whether the
/// Agent is caught up.
#[expect(clippy::disallowed_methods, reason = "LN11662 exception")]
async fn drain_agent(
    queue: &Path,
    socket: &Path,
    agent: &str,
    items: Vec<rpc::spool::Entry>,
) -> (usize, bool) {
    let mut done = 0;
    for entry in items {
        let Ok(text) = entry.line() else {
            return (done, false);
        };
        let Ok(line) = serde_json::from_str::<Value>(&text) else {
            continue;
        };
        drop(text);
        let (marked_queue, marked_id) = (queue.to_owned(), entry.id.clone());
        match tokio::task::spawn_blocking(move || rpc::spool::hold(&marked_queue, &marked_id)).await
        {
            Ok(Ok(rpc::spool::Hand::Marked)) => {}
            Ok(Ok(rpc::spool::Hand::SetAside)) => {
                log::warn!(
                    "spool: set aside {}, in hand when two Daemons died; its Agent {agent} may be waiting",
                    entry.id
                );
                crate::bridge::note_set_aside(&line, &entry.id, socket).await;
                done += 1;
                continue;
            }
            _ => return (done, false),
        }
        let applied = crate::bridge::apply(&line, socket).await;
        let (released, marked_id) = (queue.to_owned(), entry.id.clone());
        let _ =
            tokio::task::spawn_blocking(move || rpc::spool::release(&released, &marked_id)).await;
        match applied {
            Some(Ok(())) => {}
            Some(Err(error)) if over(&error, agent, socket).await => {
                log::warn!(
                    "spool: dropped {}, its Agent {agent} has ended or the Daemon has removed it",
                    entry.id
                );
            }
            _ => return (done, false),
        }
        let (queue, id) = (queue.to_owned(), entry.id);
        if !tokio::task::spawn_blocking(move || rpc::spool::remove(&queue, &id))
            .await
            .is_ok_and(|removed| removed.is_ok())
        {
            return (done, false);
        }
        done += 1;
    }
    (done, true)
}

/// A8535, A8551, SP8684d, SP8684k: the Daemon answered `not_found` for this very Agent, by code and
/// never by message, and its Rail, once it lists nodes, holds none for it or lists it done, so no
/// later try can apply its items.
async fn over(error: &rpc::RpcError, agent: &str, socket: &Path) -> bool {
    error.code == rpc::code::NOT_FOUND && crate::bridge::agent_over(agent, socket).await
}

/// This Daemon's owed items, by Agent: one read of its own queue, names only; `skip` refuses Agents.
fn owed(queue: &Path, skip: impl Fn(&str) -> bool) -> Vec<(String, Vec<rpc::spool::Entry>)> {
    *SCANS.lock().entry(queue.to_owned()).or_default() += 1;
    let mut by_agent: Vec<(String, Vec<rpc::spool::Entry>)> = Vec::new();
    for entry in rpc::spool::pending_of(queue, |agent| !skip(agent)).unwrap_or_default() {
        match by_agent.last_mut() {
            Some((agent, items)) if agent == entry.agent() => items.push(entry),
            _ => by_agent.push((entry.agent().to_owned(), vec![entry])),
        }
    }
    by_agent
}

/// Apply every owed item once, the Agents side by side. Returns how many items left the queue.
pub async fn drain_once(root: &Path, socket: &Path) -> usize {
    let queue = rpc::spool::queue(root, socket);
    let mut workers = tokio::task::JoinSet::new();
    for (agent, items) in owed(&queue, |_| false) {
        let (queue, socket) = (queue.clone(), socket.to_owned());
        workers.spawn(async move { drain_agent(&queue, &socket, &agent, items).await.0 });
    }
    let mut total = 0;
    while let Some(done) = workers.join_next().await {
        total += done.unwrap_or(0);
    }
    total
}

/// Drain this Daemon's queue for as long as it runs. Each Agent has its own worker, started when
/// its first item appears and never joined with another's, so one Agent's slow answer holds only
/// its own items. An Agent whose worker could not finish is tried again after `RETRY`, then ever less
/// often (`Backoff`). The queue is
/// read when its folder changes, while a worker runs, when a retry falls due every `REPAIR`, and every `ACTIVE_POLL` for `ACTIVE_FOR` after an item.
pub async fn run(root: PathBuf, socket: PathBuf) {
    run_on(root, socket, true).await;
}

/// `run` without the filesystem watch: only the repair pass and the workers' own polls wake it.
pub async fn run_repair_only(root: PathBuf, socket: PathBuf) {
    run_on(root, socket, false).await;
}

#[expect(clippy::disallowed_methods, reason = "LN11662 exception")]
async fn run_on(root: PathBuf, socket: PathBuf, watch: bool) {
    const EXPIRY_PASS: std::time::Duration = std::time::Duration::from_secs(60 * 60);
    let queue = rpc::spool::queue(&root, &socket);
    let (events, mut changed) = crate::bell::bell(1);
    // `events` stays alive here, so a stream that never delivers leaves `changed` pending. The
    // stream watches the nearest existing parent until the first spooled line makes the queue.
    let sender = events.clone();
    let _watch = watch.then(|| {
        agents::file_stream::shared().register(&queue, agents::file_stream::Scope::Folder, {
            move |_| {
                sender.send();
            }
        })
    });
    let mut workers: HashMap<String, DrainRun> = HashMap::new();
    let mut backoff = Backoff::default();
    let mut last_expiry: Option<Instant> = None;
    let mut active_until = tokio::time::Instant::now() + ACTIVE_FOR;
    loop {
        if last_expiry.is_none_or(|at| at.elapsed() >= EXPIRY_PASS) {
            last_expiry = Some(Instant::now());
            let (root, own) = (root.clone(), queue.clone());
            let _ = tokio::task::spawn_blocking(move || {
                rpc::spool::expire(&root, &own, rpc::spool::EXPIRY)
            })
            .await;
        }
        tick(&queue, &socket, &mut workers, &mut backoff).await;
        let now = Instant::now();
        if !workers.is_empty() {
            active_until = tokio::time::Instant::now() + ACTIVE_FOR;
        }
        let wait = if !workers.is_empty() {
            POLL
        } else {
            let idle = if watch && tokio::time::Instant::now() < active_until {
                ACTIVE_POLL
            } else {
                REPAIR
            };
            backoff
                .next_due(now)
                .map_or(idle, |at| at.saturating_duration_since(now))
                .min(idle)
        };
        tokio::select! {
            _ = changed.recv() => while changed.try_recv().is_ok() {},
            () = tokio::time::sleep(wait) => {}
        }
    }
}

/// One Agent's running worker: how many items left the queue, and whether the Agent is caught up.
pub type DrainRun = tokio::task::JoinHandle<(usize, bool)>;

/// One pass: collect the finished workers and start one for each Agent that has items owed.
pub async fn tick(
    queue: &Path,
    socket: &Path,
    workers: &mut HashMap<String, DrainRun>,
    backoff: &mut Backoff,
) {
    let finished: Vec<String> = workers
        .iter()
        .filter(|(_, worker)| worker.is_finished())
        .map(|(agent, _)| agent.clone())
        .collect();
    for agent in finished {
        let Some(worker) = workers.remove(&agent) else {
            continue;
        };
        match worker.await {
            Ok((_, true)) => backoff.caught_up(&agent),
            Ok((done, false)) => backoff.failed(agent, done > 0, Instant::now()),
            Err(_) => backoff.failed(agent, false, Instant::now()),
        }
    }
    let now = Instant::now();
    for (agent, items) in owed(queue, |agent| {
        workers.contains_key(agent) || backoff.waiting(agent, now)
    }) {
        let (queue, socket, name) = (queue.to_owned(), socket.to_owned(), agent.clone());
        workers.insert(
            agent,
            tokio::spawn(async move { drain_agent(&queue, &socket, &name, items).await }),
        );
    }
}

/// SP8684j: bind a socket path a retained program still calls, and drain its queue. A path that
/// fails to bind gets no drain; returns whether it is served.
pub async fn serve_old_path(daemon: &Arc<crate::Daemon>, root: &Path, old: PathBuf) -> bool {
    if old.exists() && tokio::net::UnixStream::connect(&old).await.is_err() {
        let _ = std::fs::remove_file(&old);
    }
    let Ok(extra) = tokio::net::UnixListener::bind(&old) else {
        return false;
    };
    tokio::spawn(crate::accept(extra, Arc::clone(daemon)));
    tokio::spawn(run(root.to_owned(), old));
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    /// SP8684k: an Agent whose line stays refused is tried ever less often, and an Agent that moves
    /// a line, or catches up, is tried at the first pace again.
    #[test]
    fn sp8684k_a_refused_agent_is_tried_ever_less_often() {
        let (now, mut backoff) = (Instant::now(), Backoff::default());
        let mut waits = Vec::new();
        for _ in 0..12 {
            backoff.failed("519".to_owned(), false, now);
            waits.push(backoff.next_due(now).unwrap() - now);
        }
        assert_eq!(waits[0], RETRY);
        assert!(waits.windows(2).all(|pair| pair[0] <= pair[1]));
        assert!(waits.iter().all(|wait| *wait <= RETRY_CAP));
        assert!(waits[11] > waits[0] * 8);
        assert!(backoff.waiting("519", now) && !backoff.waiting("520", now));
        assert!(!backoff.waiting("519", now + RETRY_CAP));
        assert!(backoff.next_due(now + RETRY_CAP).is_none());

        backoff.failed("519".to_owned(), true, now);
        assert_eq!(backoff.next_due(now).unwrap() - now, RETRY);
        backoff.caught_up("519");
        assert!(backoff.next_due(now).is_none());
    }
}
