#![allow(clippy::print_stderr)]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
use std::collections::{BTreeMap, BTreeSet};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
use std::time::Duration;

use contracts::terminal::SpawnParams;
use rpc::Bus;
use serde_json::{Value, json};
use terminal::Terminals;
use terminal::reconcile::{apply, labels, parse, reconcile};

const PROJECT: &str = "mc58";
const STEPS: usize = 30;
const SEQUENCES: u64 = 200;
const WORKERS: u64 = 16;
const TIMEOUT: Duration = Duration::from_secs(15);

#[derive(Clone, Copy, Debug)]
enum Event {
    DaemonRestart,
    CoreRestart,
    CoreUpgrade,
    SecondDaemon,
    KillProgram(usize),
    DeleteAgent(usize),
}

fn sequence(seed: u64, steps: usize) -> Vec<Event> {
    let mut rng = fastrand::Rng::with_seed(seed);
    (0..steps)
        .map(|_| match rng.u8(..6) {
            0 => Event::DaemonRestart,
            1 => Event::CoreRestart,
            2 => Event::CoreUpgrade,
            3 => Event::SecondDaemon,
            4 => Event::KillProgram(rng.usize(..)),
            _ => Event::DeleteAgent(rng.usize(..)),
        })
        .collect()
}

struct Seed(u64);

impl Drop for Seed {
    fn drop(&mut self) {
        if std::thread::panicking() {
            eprintln!(
                "MC58 failed at seed {}: rerun with MC58_SEED={}",
                self.0, self.0
            );
        }
    }
}

fn link_core(dir: &Path, name: &str, body: &str) {
    static SCRIPTS: Mutex<Option<tempfile::TempDir>> = Mutex::new(None);
    let mut scripts = SCRIPTS.lock().unwrap();
    let script = scripts
        .get_or_insert_with(|| tempfile::tempdir().unwrap())
        .path()
        .join(name);
    if !script.exists() {
        std::fs::write(&script, format!("#!/bin/sh\nhere=\"${{0%/*}}\"\n{body}\n")).unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    std::os::unix::fs::symlink(&script, dir.join("core")).unwrap();
}

fn ps() -> BTreeMap<u32, u32> {
    let out = Command::new("ps")
        .args(["-A", "-o", "pid=,ppid="])
        .output()
        .unwrap();
    String::from_utf8(out.stdout)
        .unwrap()
        .lines()
        .filter_map(|line| {
            let mut fields = line.split_whitespace().map(str::parse::<u32>);
            Some((fields.next()?.ok()?, fields.next()?.ok()?))
        })
        .collect()
}

fn kill(pid: u32) {
    let _ = nix::sys::signal::kill(
        nix::unistd::Pid::from_raw(i32::try_from(pid).unwrap()),
        nix::sys::signal::SIGKILL,
    );
}

async fn until<F: Future<Output = bool>>(what: &str, mut done: impl FnMut() -> F) {
    let mut tick = tokio::time::interval(Duration::from_millis(10));
    tokio::time::timeout(TIMEOUT, async {
        while !done().await {
            tick.tick().await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("never: {what}"));
}

struct Core {
    dir: tempfile::TempDir,
}

impl Core {
    fn test() -> Self {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("herdr-core-persist"), "").unwrap();
        link_core(
            dir.path(),
            "test-core",
            &format!(
                "TMPDIR=\"$here\" exec '{}' \"$@\"",
                env!("CARGO_BIN_EXE_herdr-core-test")
            ),
        );
        Self { dir }
    }

    fn wrapper(&self) -> PathBuf {
        self.dir.path().join("core")
    }

    async fn connect(&self) -> herdr::Conn {
        let mut command = tokio::process::Command::new(self.wrapper());
        command.arg("connect");
        herdr::Conn::spawn(command, TIMEOUT).await.unwrap()
    }

    fn pid(&self) -> u32 {
        let pid = std::fs::read_to_string(self.dir.path().join("herdr-core.pid")).unwrap();
        pid.trim().parse().unwrap()
    }

    async fn restart(&self) {
        let gone = self.pid();
        kill(gone);
        until("the core ends", || {
            std::future::ready(!ps().contains_key(&gone))
        })
        .await;
    }

    async fn upgrade(&self) {
        let file = self.dir.path().join("herdr-core-upgrade");
        std::fs::write(&file, "").unwrap();
        until("the test core closes its connections", || {
            std::future::ready(!file.exists())
        })
        .await;
    }
}

impl Drop for Core {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(self.dir.path().join("herdr-core-persist"));
    }
}

struct Daemon {
    terminals: Terminals,
    conn: herdr::Conn,
    data: tempfile::TempDir,
}

impl Daemon {
    async fn start(core: &Core) -> Self {
        let data = tempfile::tempdir().unwrap();
        let terminals = Terminals::open(data.path(), Bus::new())
            .unwrap()
            .with_core(core.wrapper());
        Self {
            terminals,
            conn: core.connect().await,
            data,
        }
    }

    async fn settle(&mut self, core: &Core, agents: &[String]) -> Vec<String> {
        let steps = match reconcile(&self.conn, PROJECT, agents).await {
            Ok((_, steps)) => steps,
            Err(herdr::Error::Closed) => {
                self.conn = core.connect().await;
                reconcile(&self.conn, PROJECT, agents).await.unwrap().1
            }
            Err(err) => panic!("reconcile: {err}"),
        };
        for step in &steps {
            if let Err(err) = apply(&self.conn, step).await {
                assert!(
                    matches!(&err, herdr::Error::Rpc(e) if e.kind == "not_found"),
                    "{step:?}: {err}"
                );
            }
        }
        let mut shown = Vec::new();
        for agent in agents {
            for _ in 0..2 {
                let params = SpawnParams {
                    cwd: self.data.path().to_string_lossy().into_owned(),
                    command: Some(vec!["cat".into()]),
                    env: BTreeMap::new(),
                    unset: Vec::new(),
                    cols: 80,
                    rows: 24,
                    machine: None,
                };
                match self
                    .terminals
                    .spawn_labelled(params, labels(PROJECT, agent, "1", None, None))
                    .await
                {
                    Ok(_) => break,
                    Err(err) => shown.push(err.message),
                }
            }
        }
        shown
    }
}

async fn listed(core: &Core) -> Value {
    core.connect()
        .await
        .call("terminal.list", json!({"all": true}))
        .await
        .unwrap()
}

fn pid_of(list: &Value, address: &str) -> Option<u32> {
    list["terminals"]
        .as_array()?
        .iter()
        .find(|t| t["address"] == address)?["pid"]
        .as_u64()
        .and_then(|pid| u32::try_from(pid).ok())
}

async fn kill_program(core: &Core, n: usize) {
    let list = listed(core).await;
    let live: Vec<_> = parse(PROJECT, &list)
        .into_iter()
        .filter(|t| !t.finished)
        .collect();
    let Some(target) = live.get(n % live.len().max(1)) else {
        return;
    };
    let Some(pid) = pid_of(&list, &target.address) else {
        return;
    };
    kill(pid);
    let conn = core.connect().await;
    let conn = &conn;
    until(&format!("{} finished", target.address), || async move {
        let got = conn
            .call("terminal.get", json!({"terminal": target.address}))
            .await
            .unwrap();
        got["state"] == "finished"
    })
    .await;
}

fn shows_core_word(message: &str) -> bool {
    const CODES: [&str; 7] = [
        "core_missing",
        "unsupported_generation",
        "core_closed",
        "core_silent",
        "core_error",
        "core_protocol",
        "core_io",
    ];
    let coded = message.splitn(3, ": ").take(2).any(|s| CODES.contains(&s));
    !coded && message.to_lowercase().contains("herdr")
}

async fn check(core: &Core, agents: &[String], shown: &[String]) -> Vec<String> {
    let list = listed(core).await;
    let ours = parse(PROJECT, &list);
    let mut broken = Vec::new();
    for agent in agents {
        let n = ours
            .iter()
            .filter(|t| &t.agent == agent && !t.finished)
            .count();
        if n != 1 {
            broken.push(format!("Agent {agent} runs {n} programs"));
        }
    }
    for t in &ours {
        if !agents.contains(&t.agent) {
            broken.push(format!(
                "{} is labelled with gone Agent {}",
                t.address, t.agent
            ));
        }
        if t.finished {
            broken.push(format!("{} is finished and kept", t.address));
        }
    }
    broken.extend(
        shown
            .iter()
            .filter(|m| shows_core_word(m))
            .map(|m| format!("the App shows {m:?}")),
    );
    let listed_pids: BTreeSet<u32> = list["terminals"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|t| t["state"] == "live")
        .filter_map(|t| t["pid"].as_u64().and_then(|p| u32::try_from(p).ok()))
        .collect();
    let parent = core.pid();
    let running: BTreeSet<u32> = ps()
        .into_iter()
        .filter(|(_, ppid)| *ppid == parent)
        .map(|(pid, _)| pid)
        .collect();
    if listed_pids != running {
        broken.push(format!(
            "the core lists programs {listed_pids:?} where ps runs {running:?}"
        ));
    }
    broken
}

async fn run(core: &Core, seed: u64) -> Vec<String> {
    let _seed = Seed(seed);
    let mut agents: Vec<String> = (1..=3).map(|n| format!("a{n}")).collect();
    let mut next = agents.len() + 1;
    let mut daemons = vec![Daemon::start(core).await];
    let mut shown = daemons[0].settle(core, &agents).await;
    for event in sequence(seed, STEPS) {
        match event {
            Event::DaemonRestart => daemons[0] = Daemon::start(core).await,
            Event::CoreRestart => core.restart().await,
            Event::CoreUpgrade => core.upgrade().await,
            Event::SecondDaemon => {
                daemons.truncate(1);
                daemons.push(Daemon::start(core).await);
            }
            Event::KillProgram(n) => kill_program(core, n).await,
            Event::DeleteAgent(n) => {
                agents.remove(n % agents.len());
                agents.push(format!("a{next}"));
                next += 1;
            }
        }
        match daemons.as_mut_slice() {
            [one, two] => {
                let (a, b) = tokio::join!(one.settle(core, &agents), two.settle(core, &agents));
                shown.extend(a.into_iter().chain(b));
            }
            [one] => shown.extend(one.settle(core, &agents).await),
            _ => unreachable!(),
        }
    }
    shown.extend(daemons[0].settle(core, &agents).await);
    check(core, &agents, &shown)
        .await
        .into_iter()
        .map(|b| format!("seed {seed}: {b}"))
        .collect()
}

fn first_seed() -> u64 {
    std::env::var("MC58_SEED")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or_else(|| fastrand::u64(..))
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn mc58_random_sequences_keep_four_invariants() {
    let first = first_seed();
    let count = std::env::var("MC58_SEQUENCES")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(SEQUENCES);
    let mut workers = tokio::task::JoinSet::new();
    for worker in 0..WORKERS {
        workers.spawn(async move {
            let mut broken = Vec::new();
            for n in (worker..count).step_by(usize::try_from(WORKERS).unwrap()) {
                broken.extend(run(&Core::test(), first.wrapping_add(n)).await);
            }
            broken
        });
    }
    let broken: Vec<String> = workers.join_all().await.into_iter().flatten().collect();
    assert!(
        broken.is_empty(),
        "{} of {count} sequences from MC58_SEED={first} broke:\n{}",
        broken.len(),
        broken.join("\n")
    );
}
