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
use terminal::reconcile::{labels, parse};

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

fn sh(program: &Path, args: &[&str], env: &[(&str, &Path)], session: Option<&str>) -> String {
    let mut command = Command::new("env");
    command.arg("-i").arg("PATH=/usr/bin:/bin");
    for (name, value) in env {
        command.arg(format!("{name}={}", value.display()));
    }
    if let Some(session) = session {
        command.arg(format!("HC_SESSION={session}"));
    }
    let out = command.arg(program).args(args).output().unwrap();
    assert!(out.status.success(), "{program:?} {args:?}: {out:?}");
    String::from_utf8(out.stdout).unwrap()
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

fn ended(pid: u32) -> bool {
    !ps().contains_key(&pid)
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

enum Core {
    Test {
        dir: tempfile::TempDir,
    },
    Real {
        bin: PathBuf,
        home: tempfile::TempDir,
    },
}

impl Core {
    fn test() -> Self {
        let dir = tempfile::tempdir_in("/tmp").unwrap();
        std::fs::write(dir.path().join("herdr-core-persist"), "").unwrap();
        link_core(
            dir.path(),
            "test-core",
            &format!(
                "TMPDIR=\"$here\" HOME=\"$here\" exec '{}' \"$@\"",
                env!("CARGO_BIN_EXE_herdr-core-test")
            ),
        );
        Self::Test { dir }
    }

    fn real(bin: &Path) -> Self {
        let home = tempfile::Builder::new()
            .prefix("mc58-")
            .tempdir_in("/tmp")
            .unwrap();
        std::fs::write(home.path().join("herdr-core-persist"), "").unwrap();
        link_core(
            home.path(),
            "real-core",
            &format!(
                "exec env -i PATH=/usr/bin:/bin HOME=\"$here\" '{}' \"$@\"",
                bin.display()
            ),
        );
        Self::Real {
            bin: bin.to_owned(),
            home,
        }
    }

    fn home(&self) -> &Path {
        match self {
            Self::Test { dir } => dir.path(),
            Self::Real { home, .. } => home.path(),
        }
    }

    fn sessions(&self) -> Vec<String> {
        let states = std::fs::read_dir(self.home().join(".local/state/herdr-core"));
        let mut names: Vec<_> = states
            .into_iter()
            .flatten()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    fn wrapper(&self) -> PathBuf {
        self.home().join("core")
    }

    async fn connect(&self, session: &str) -> Result<herdr::Conn, herdr::Error> {
        let mut command = tokio::process::Command::new(self.wrapper());
        command.args(["connect", "--session", session]);
        herdr::Conn::spawn(command, TIMEOUT).await
    }

    fn status(bin: &Path, home: &Path, session: &str) -> Value {
        serde_json::from_str(&sh(
            bin,
            &["server", "status", "--json"],
            &[("HOME", home)],
            Some(session),
        ))
        .unwrap()
    }

    fn processes(&self) -> (Vec<u32>, Vec<u32>) {
        match self {
            Self::Test { dir } => {
                let pid = std::fs::read_to_string(dir.path().join("herdr-core.pid")).unwrap();
                (vec![pid.trim().parse().unwrap()], Vec::new())
            }
            Self::Real { bin, home } => {
                let (mut holders, mut cores) = (Vec::new(), Vec::new());
                for session in self.sessions() {
                    let (held, core) = Self::processes_of(bin, home.path(), &session);
                    holders.extend(held);
                    cores.push(core);
                }
                (holders, cores)
            }
        }
    }

    fn processes_of(bin: &Path, home: &Path, session: &str) -> (Vec<u32>, u32) {
        let status = Self::status(bin, home, session);
        let core = u32::try_from(status["pid"].as_u64().unwrap()).unwrap();
        let socket = Command::new("lsof")
            .args(["-a", "-p", &core.to_string(), "-U", "-Fn"])
            .output()
            .unwrap();
        let ours = format!("n{}/", home.display());
        assert!(
            ended(core)
                || String::from_utf8_lossy(&socket.stdout)
                    .lines()
                    .any(|line| line.starts_with(&ours)),
            "core {core} listens on no socket under {}",
            home.display()
        );
        let holders = status["holders"]
            .as_array()
            .unwrap()
            .iter()
            .map(|h| u32::try_from(h["pid"].as_u64().unwrap()).unwrap())
            .collect::<Vec<_>>();
        for holder in &holders {
            let command = Command::new("ps")
                .args(["-o", "command=", "-p", &holder.to_string()])
                .output()
                .unwrap();
            assert!(
                ended(*holder)
                    || String::from_utf8_lossy(&command.stdout)
                        .contains(&format!("--socket {}/", home.display())),
                "holder {holder} is not this test's"
            );
        }
        (holders, core)
    }

    async fn restart(&self) {
        let (holders, cores) = self.processes();
        let gone: Vec<u32> = holders.into_iter().chain(cores).collect();
        for pid in &gone {
            kill(*pid);
        }
        until("the core and its holders end", || {
            let running = ps();
            std::future::ready(gone.iter().all(|pid| !running.contains_key(pid)))
        })
        .await;
    }

    async fn upgrade(&self) {
        match self {
            Self::Test { dir } => {
                let file = dir.path().join("herdr-core-upgrade");
                std::fs::write(&file, "").unwrap();
                until("the test core closes its connections", || {
                    std::future::ready(!file.exists())
                })
                .await;
            }
            Self::Real { bin, home } => {
                self.processes();
                for session in self.sessions() {
                    sh(
                        bin,
                        &["server", "restart", "--json"],
                        &[("HOME", home.path())],
                        Some(&session),
                    );
                }
            }
        }
    }
}

impl Drop for Core {
    fn drop(&mut self) {
        match self {
            Self::Test { dir } => {
                let _ = std::fs::remove_file(dir.path().join("herdr-core-persist"));
            }
            Self::Real { .. } => {
                let (holders, cores) = self.processes();
                for pid in holders.into_iter().chain(cores) {
                    kill(pid);
                }
            }
        }
    }
}

struct Daemon {
    terminals: Terminals,
    data: tempfile::TempDir,
}

impl Daemon {
    fn start(core: &Core) -> Self {
        let data = tempfile::tempdir().unwrap();
        let terminals = Terminals::open(data.path(), Bus::new())
            .unwrap()
            .with_core(core.wrapper());
        Self { terminals, data }
    }

    async fn settle(&self, agents: &[String]) -> Vec<String> {
        for tries in 0..2 {
            match self.terminals.reconcile_open(PROJECT, agents).await {
                Ok(_) => break,
                Err(terminal::Error::NotFound(_)) => {}
                Err(_) if tries == 0 => {}
                Err(err) => panic!("reconcile: {err}"),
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
    for _ in 0..20 {
        match list_sessions(core).await {
            Err(herdr::Error::Closed) => {}
            listed => return listed.unwrap(),
        }
    }
    panic!("a session closes at each of 20 reads");
}

async fn list_sessions(core: &Core) -> Result<Value, herdr::Error> {
    let mut all = Vec::new();
    for session in core.sessions() {
        let conn = core.connect(&session).await?;
        let reply = conn.call("terminal.list", json!({"all": true})).await?;
        for terminal in reply["terminals"].as_array().unwrap() {
            let mut terminal = terminal.clone();
            let id = terminal["address"].as_str().unwrap();
            terminal["address"] = json!(format!("{session}/{id}"));
            all.push(terminal);
        }
    }
    Ok(json!({ "terminals": all }))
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
    until(&format!("{} finished", target.address), || async {
        let list = parse(PROJECT, &listed(core).await);
        list.iter()
            .all(|t| t.address != target.address || t.finished)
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
    let (parents, _) = core.processes();
    let running: BTreeSet<u32> = ps()
        .into_iter()
        .filter(|(_, parent)| parents.contains(parent))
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
    let mut daemons = vec![Daemon::start(core)];
    let mut shown = daemons[0].settle(&agents).await;
    for event in sequence(seed, STEPS) {
        match event {
            Event::DaemonRestart => daemons[0] = Daemon::start(core),
            Event::CoreRestart => core.restart().await,
            Event::CoreUpgrade => core.upgrade().await,
            Event::SecondDaemon => {
                daemons.truncate(1);
                daemons.push(Daemon::start(core));
            }
            Event::KillProgram(n) => kill_program(core, n).await,
            Event::DeleteAgent(n) => {
                agents.remove(n % agents.len());
                agents.push(format!("a{next}"));
                next += 1;
            }
        }
        match daemons.as_slice() {
            [one, two] => {
                let (a, b) = tokio::join!(one.settle(&agents), two.settle(&agents));
                shown.extend(a.into_iter().chain(b));
            }
            [one] => shown.extend(one.settle(&agents).await),
            _ => unreachable!(),
        }
    }
    shown.extend(daemons[0].settle(&agents).await);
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

fn real_core(test: &str) -> Option<PathBuf> {
    let bin = std::env::var_os("MC58_HERDR_CORE").map(PathBuf::from);
    if bin.is_none() {
        eprintln!("{test}: skipped, MC58_HERDR_CORE names no herdr-core");
    }
    bin
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn mc58_real_core_sequence_matches_ps() {
    let Some(bin) = real_core("mc58_real_core_sequence_matches_ps") else {
        return;
    };
    let pinned: Value = serde_json::from_str(
        &std::fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../herdr/schema/herdr-core-0.1.21.json"),
        )
        .unwrap(),
    )
    .unwrap();
    let core = Core::real(&bin);
    let Core::Real { home, .. } = &core else {
        unreachable!()
    };
    let schema: Value = serde_json::from_str(&sh(
        &bin,
        &["schema"],
        &[("HOME", home.path())],
        Some("mc58"),
    ))
    .unwrap();
    assert_eq!(schema["info"]["version"], pinned["version"], "MC55's pin");
    drop(core);

    let first = first_seed();
    let count = std::env::var("MC58_SEQUENCES")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(10);
    let mut broken = Vec::new();
    for n in 0..count {
        let core = Core::real(&bin);
        broken.extend(run(&core, first.wrapping_add(n)).await);
    }
    eprintln!(
        "mc58_real_core_sequence_matches_ps: {count} sequences of {STEPS} from MC58_SEED={first}"
    );
    assert!(broken.is_empty(), "{}", broken.join("\n"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn mc58_real_core_accepts_the_machine_params_roundup_sends() {
    let Some(bin) = real_core("mc58_real_core_accepts_the_machine_params_roundup_sends") else {
        return;
    };
    let core = Core::real(&bin);
    let conn = core.connect("mc58").await.unwrap();
    for (method, reply) in [
        (
            "machine.add",
            conn.machine_add("mc58-nowhere.invalid").await,
        ),
        ("machine.rm", conn.machine_rm("mc58-nobody").await),
    ] {
        match reply {
            Ok(_) => {}
            Err(herdr::Error::Rpc(e)) => assert_ne!(e.kind, "invalid_params", "{method}: {e:?}"),
            Err(e) => panic!("{method}: {e}"),
        }
    }
}
