#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::collections::HashMap;
use std::future::Future;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use rupd::bridge::{Bridges, Link};
use serde_json::{Value, json};
use std::sync::Mutex;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, duplex};
use tokio::net::{UnixListener, UnixStream};
use tokio::sync::watch;
use tokio::time::interval;

const REPORTS: usize = 100;

struct Net {
    down: AtomicBool,
    paused: watch::Sender<bool>,
    epoch: watch::Sender<usize>,
    acks: AtomicUsize,
    dropped: AtomicUsize,
    restarts: watch::Sender<usize>,
    applied: Mutex<Vec<String>>,
}

impl Net {
    fn new() -> Self {
        Self {
            down: AtomicBool::new(false),
            paused: watch::channel(false).0,
            epoch: watch::channel(0).0,
            acks: AtomicUsize::new(0),
            dropped: AtomicUsize::new(0),
            restarts: watch::channel(0).0,
            applied: Mutex::new(Vec::new()),
        }
    }

    fn cut_links(&self) {
        self.epoch.send_modify(|epoch| *epoch += 1);
    }

    async fn unpaused(&self) {
        let _ = self.paused.subscribe().wait_for(|paused| !paused).await;
    }
}

fn fake_rupd(socket: &Path, net: Arc<Net>, marks: bool) {
    let listener = UnixListener::bind(socket).unwrap();
    let held = Arc::new(Mutex::new(HashMap::<String, u64>::new()));
    tokio::spawn(async move {
        loop {
            let (stream, _) = listener.accept().await.unwrap();
            let (net, held) = (Arc::clone(&net), Arc::clone(&held));
            let restarted = net.restarts.subscribe();
            let born = *restarted.borrow();
            let gone = {
                let mut restarted = restarted;
                async move {
                    let _ = restarted.wait_for(|restarts| *restarts != born).await;
                }
            };
            let conn = async move {
                let (read, mut write) = stream.into_split();
                let mut lines = BufReader::new(read).lines();
                while let Ok(Some(line)) = lines.next_line().await {
                    let request: Value = serde_json::from_str(&line).unwrap();
                    if let Some(report) = request["params"]["report"].as_str() {
                        let (agent, seq) = report.rsplit_once(':').unwrap();
                        let seq: u64 = seq.parse().unwrap();
                        let mut marks_by_agent = held.lock().unwrap();
                        let mark = marks_by_agent.entry(agent.to_owned()).or_default();
                        if !marks || seq > *mark {
                            *mark = (*mark).max(seq);
                            net.applied.lock().unwrap().push(report.to_owned());
                        }
                    }
                    let reply = json!({"jsonrpc": "2.0", "id": request["id"], "result": null});
                    let _ = write.write_all(format!("{reply}\n").as_bytes()).await;
                }
            };
            tokio::spawn(async move {
                tokio::select! { () = conn => {}, () = gone => {} }
            });
        }
    });
}

fn dial(relay: std::path::PathBuf, net: Arc<Net>) -> Bridges {
    Bridges::with_dial(move |_| {
        let (relay, net) = (relay.clone(), Arc::clone(&net));
        Box::pin(async move {
            if net.down.load(Ordering::SeqCst) {
                return Err(std::io::ErrorKind::ConnectionRefused.into());
            }
            let (machine_read, machine_write) = UnixStream::connect(&relay).await?.into_split();
            let (bridge_read, mut to_bridge) = duplex(1 << 16);
            let (from_bridge, bridge_write) = duplex(1 << 16);
            let born = *net.epoch.borrow();
            let alive = {
                let net = Arc::clone(&net);
                move || *net.epoch.borrow() == born
            };
            let (up_alive, down_alive, up_net) = (alive.clone(), alive, Arc::clone(&net));
            spawn_until_cut(Arc::clone(&net), born, async move {
                let mut lines = BufReader::new(from_bridge).lines();
                let mut machine_write = machine_write;
                while let Ok(Some(line)) = lines.next_line().await {
                    up_net.unpaused().await;
                    if !up_alive() {
                        return;
                    }
                    let ack = line.contains("\"ack\"");
                    if ack && up_net.acks.fetch_add(1, Ordering::SeqCst) % 7 == 6 {
                        up_net.dropped.fetch_add(1, Ordering::SeqCst);
                        up_net.cut_links();
                        return;
                    }
                    if machine_write
                        .write_all(format!("{line}\n").as_bytes())
                        .await
                        .is_err()
                    {
                        return;
                    }
                }
            });
            let down_net = Arc::clone(&net);
            spawn_until_cut(Arc::clone(&net), born, async move {
                let mut lines = BufReader::new(machine_read).lines();
                while let Ok(Some(line)) = lines.next_line().await {
                    down_net.unpaused().await;
                    if !down_alive()
                        || to_bridge
                            .write_all(format!("{line}\n").as_bytes())
                            .await
                            .is_err()
                    {
                        return;
                    }
                }
            });
            Ok(Link {
                read: Box::new(bridge_read),
                write: Box::new(bridge_write),
                hold: Box::new(()),
            })
        })
    })
}

fn spawn_until_cut(net: Arc<Net>, born: usize, task: impl Future<Output = ()> + Send + 'static) {
    tokio::spawn(async move {
        let cut = async {
            let _ = net.epoch.subscribe().wait_for(|epoch| *epoch != born).await;
        };
        tokio::select! { () = task => {}, () = cut => {} }
    });
}

async fn start_relay(dir: &Path) -> Child {
    let child = Command::new(env!("CARGO_BIN_EXE_rup"))
        .arg("relay")
        .env("ROUNDUP_MACHINE", "1")
        .env("RUPQ_DIR", dir.join("rupq"))
        .env("RUPQ_RELAY_SOCK", dir.join("relay.sock"))
        .env("RUPQ_LIVE_SOCK", dir.join("live.sock"))
        .spawn()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut poll = interval(Duration::from_millis(10));
    while !dir.join("relay.sock").exists() || !dir.join("live.sock").exists() {
        assert!(Instant::now() < deadline, "the relay did not start");
        poll.tick().await;
    }
    child
}

fn report(dir: &Path) -> Child {
    let mut child = Command::new(env!("CARGO_BIN_EXE_rup"))
        .args(["signal", "a1"])
        .env("ROUNDUP_MACHINE", "1")
        .env("ROUNDUP_ATTEMPT", "1")
        .env("RUPD_SOCKET", dir.join("none.sock"))
        .env("RUPQ_DIR", dir.join("rupq"))
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    std::io::Write::write_all(&mut child.stdin.take().unwrap(), b"{}").unwrap();
    child
}

async fn run(marks: bool, fault: impl AsyncFnOnce(&Net)) -> (Vec<String>, Arc<Net>) {
    let mut fault = Some(fault);
    let dir = tempfile::tempdir().unwrap();
    let net = Arc::new(Net::new());
    fake_rupd(&dir.path().join("rupd.sock"), Arc::clone(&net), marks);
    let mut relay = start_relay(dir.path()).await;
    let bridges = dial(dir.path().join("relay.sock"), Arc::clone(&net));
    bridges.serving(&dir.path().join("rupd.sock"));
    bridges.sync(&[("box".to_owned(), "box".to_owned())]);
    let mut sent = Vec::new();
    let mut pace = interval(Duration::from_millis(50));
    for n in 0..REPORTS {
        sent.push(report(dir.path()));
        if n == REPORTS / 3
            && let Some(fault) = fault.take()
        {
            fault(&net).await;
        }
        pace.tick().await;
    }
    for mut child in sent {
        if !child.wait().unwrap().success() {
            assert!(report(dir.path()).wait().unwrap().success());
        }
    }
    let deadline = Instant::now() + Duration::from_secs(30);
    let drained = || {
        rpc::spool::pending(&rpc::spool::machine_queue(&dir.path().join("rupq")))
            .is_ok_and(|items| items.is_empty())
    };
    let mut poll = interval(Duration::from_millis(50));
    while !(net.applied.lock().unwrap().len() >= REPORTS && drained()) && Instant::now() < deadline
    {
        poll.tick().await;
    }
    tokio::time::sleep(Duration::from_secs(1)).await;
    relay.kill().unwrap();
    relay.wait().unwrap();
    let applied = net.applied.lock().unwrap().clone();
    (applied, net)
}

fn expected() -> Vec<String> {
    (1..=REPORTS).map(|n| format!("a1:{n}")).collect()
}

async fn cut(net: &Net) {
    net.down.store(true, Ordering::SeqCst);
    net.cut_links();
    tokio::time::sleep(Duration::from_millis(400)).await;
    net.down.store(false, Ordering::SeqCst);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn mc24_link_killed_loses_none_doubles_none() {
    assert_eq!(run(true, async |net| cut(net).await).await.0, expected());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn mc24_link_paused_loses_none_doubles_none() {
    let (applied, _) = run(true, async |net| {
        net.paused.send_replace(true);
        tokio::time::sleep(Duration::from_millis(400)).await;
        net.paused.send_replace(false);
    })
    .await;
    assert_eq!(applied, expected());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn mc24_the_harness_sees_a_double_without_the_mark() {
    let (applied, _) = run(false, async |net| cut(net).await).await;
    assert!(applied.len() > REPORTS, "{} applied", applied.len());
    let mut seen = applied.clone();
    seen.sort();
    seen.dedup();
    assert_eq!(seen.len(), REPORTS, "none lost");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn mc24_a_lost_ack_doubles_none() {
    let (applied, net) = run(true, async |_| {}).await;
    assert_eq!(applied, expected());
    let dropped = net.dropped.load(Ordering::SeqCst);
    assert!(dropped >= 14, "{dropped} acks dropped");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn mc24_rupd_restart_mid_run_loses_none_doubles_none() {
    let (applied, net) = run(true, async |net| {
        net.restarts.send_modify(|restarts| *restarts += 1);
        cut(net).await;
    })
    .await;
    assert_eq!(applied, expected());
    assert_eq!(*net.restarts.borrow(), 1, "rupd restarted once");
}
