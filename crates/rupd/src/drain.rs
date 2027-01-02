use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use backon::{BackoffBuilder, ExponentialBuilder};
use serde_json::Value;

const POLL: Duration = Duration::from_millis(100);

const REPAIR: Duration = Duration::from_secs(30);

const ACTIVE_FOR: Duration = Duration::from_secs(60);

const ACTIVE_POLL: Duration = Duration::from_secs(1);

static SCANS: parking_lot::Mutex<BTreeMap<PathBuf, usize>> =
    parking_lot::Mutex::new(BTreeMap::new());

pub fn scans(queue: &Path) -> usize {
    SCANS.lock().get(queue).copied().unwrap_or(0)
}

const RETRY: Duration = Duration::from_secs(2);

const RETRY_CAP: Duration = Duration::from_secs(30);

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

    fn next_due(&self, now: Instant) -> Option<Instant> {
        self.0
            .values()
            .map(|(at, _)| *at)
            .filter(|at| *at > now)
            .min()
    }
}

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
        if text.is_empty() {
            log::warn!("spool: {} is empty, cut off by a power loss", entry.id);
            let _ = rpc::spool::remove(queue, &entry.id);
            continue;
        }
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

async fn over(error: &rpc::RpcError, agent: &str, socket: &Path) -> bool {
    error.code == rpc::code::NOT_FOUND && crate::bridge::agent_over(agent, socket).await
}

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

pub async fn drain_once(root: &Path, socket: &Path) -> usize {
    drain_queue(&rpc::spool::queue(root, socket), socket).await
}

async fn drain_queue(queue: &Path, socket: &Path) -> usize {
    let mut workers = tokio::task::JoinSet::new();
    for (agent, items) in owed(queue, |_| false) {
        let (queue, socket) = (queue.to_owned(), socket.to_owned());
        workers.spawn(async move { drain_agent(&queue, &socket, &agent, items).await.0 });
    }
    let mut total = 0;
    while let Some(done) = workers.join_next().await {
        total += done.unwrap_or(0);
    }
    total
}

pub async fn run(root: PathBuf, socket: PathBuf) {
    run_on(root, socket, true, true).await;
}

pub async fn run_unwatched(root: PathBuf, socket: PathBuf) {
    run_on(root, socket, false, true).await;
}

pub async fn run_after(root: PathBuf, socket: PathBuf, former: Option<PathBuf>) {
    if let Some(former) = former {
        drain_queue(&rpc::spool::queue(&root, &former), &socket).await;
    }
    run(root, socket).await;
}

pub async fn run_repair_only(root: PathBuf, socket: PathBuf) {
    run_on(root, socket, false, false).await;
}

#[expect(clippy::disallowed_methods, reason = "LN11662 exception")]
async fn run_on(root: PathBuf, socket: PathBuf, watch: bool, doorbell: bool) {
    const EXPIRY_PASS: std::time::Duration = std::time::Duration::from_secs(60 * 60);
    let queue = rpc::spool::queue(&root, &socket);
    let (events, mut changed) = crate::bell::bell(1);
    let sender = events.clone();
    let _watch = watch.then(|| {
        agents::file_stream::shared().register(&queue, agents::file_stream::Scope::Folder, {
            move |_| {
                sender.send();
            }
        })
    });
    let doorbell = doorbell
        .then(|| rpc::spool::Doorbell::hang(&queue))
        .and_then(|hung| {
            hung.inspect_err(|err| {
                log::warn!(
                    "spool: no doorbell, so a Status waits for a file watch or a timer: {err}"
                );
            })
            .ok()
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
            () = rung(doorbell.as_ref()) => {}
            () = tokio::time::sleep(wait) => {}
        }
    }
}

async fn rung(doorbell: Option<&rpc::spool::Doorbell>) {
    match doorbell {
        Some(doorbell) => doorbell.rung().await,
        None => std::future::pending().await,
    }
}

pub type DrainRun = tokio::task::JoinHandle<(usize, bool)>;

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
