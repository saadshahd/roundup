#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#[path = "../../rupd/tests/support/rupd_harness.rs"]
mod rupd_harness;

use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

const SEED: u64 = 5220;
const AGENTS: usize = 300;
const WORKSTREAMS: usize = 10;
const BIG_TRANSCRIPTS: usize = 6;
const TODOS: usize = 1_000;
const CHANGES_PER_TODO: usize = 16;
const PADS: usize = 100;
const EVENTS: usize = 9_000;
const CALLS: usize = 25;
const TIMEOUT: Duration = Duration::from_secs(10);
const WARM_TIMEOUT: Duration = Duration::from_secs(60);

const SAMPLED: [&str; 16] = [
    "agent.extras",
    "agent.loads",
    "ask.list",
    "daemon.methods",
    "daemon.ping",
    "mac.load",
    "machine.list",
    "models.list",
    "pad.list",
    "project.get",
    "rail.tree",
    "terminal.list",
    "todo.list",
    "todo.listHanded",
    "todo.unread",
    "workstream.queue",
];
const SET_AUTO: &str = "workstream.setAuto";

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn text(&mut self, len: usize) -> String {
        const WORDS: [&str; 8] = [
            "rail", "agent", "todo", "pad", "queue", "fix", "read", "daemon",
        ];
        let mut out = String::with_capacity(len + 8);
        while out.len() < len {
            out.push_str(WORDS[(self.next() % 8) as usize]);
            out.push(' ');
        }
        out
    }

    fn uuid(&mut self) -> String {
        let (a, b) = (self.next(), self.next());
        format!(
            "{:08x}-{:04x}-4{:03x}-8{:03x}-{:012x}",
            a >> 32,
            (a >> 16) & 0xffff,
            a & 0xfff,
            (b >> 52) & 0xfff,
            b & 0xffff_ffff_ffff
        )
    }
}

fn rupd() -> PathBuf {
    let bin = std::env::current_exe()
        .unwrap()
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("rupd");
    assert!(
        bin.is_file(),
        "build rupd before running the large-Project gate"
    );
    bin
}

fn start(project: &Path, data: &Path, config: &Path) -> rupd_harness::Rupd {
    let data = data.to_owned();
    let config = config.to_owned();
    let mut daemon = rupd_harness::start(&rupd(), project, false, move |command| {
        command
            .env("ROUNDUP_DATA_DIR", data)
            .env("CLAUDE_CONFIG_DIR", config)
            .env(
                "ROUNDUP_SIDECAR_DIR",
                concat!(env!("CARGO_MANIFEST_DIR"), "/../../packages/sidecar"),
            );
    });
    if let Some(mut pipe) = daemon.stderr.take() {
        agents::lane::thread("test", move || {
            std::io::copy(&mut pipe, &mut std::io::sink())
        })
        .unwrap();
    }
    daemon
}

fn transcript(path: &Path, id: &str, size: usize, rng: &mut Rng) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let mut block = String::new();
    for turn in 0..64 {
        let role = if turn % 2 == 0 { "user" } else { "assistant" };
        block.push_str(
            &json!({"type": role, "sessionId": id, "message": {"role": role, "content": rng.text(4000)}})
                .to_string(),
        );
        block.push('\n');
    }
    let mut file = std::io::BufWriter::new(std::fs::File::create(path).unwrap());
    let mut written = 0;
    while written < size {
        file.write_all(block.as_bytes()).unwrap();
        written += block.len();
    }
    let last = json!({"type": "assistant", "sessionId": id, "message": {"model": "claude-haiku-4-5", "usage": {"input_tokens": 1000, "cache_read_input_tokens": 2000, "output_tokens": 10}}});
    writeln!(file, "{last}").unwrap();
}

struct Project {
    root: tempfile::TempDir,
}

impl Project {
    fn project(&self) -> PathBuf {
        self.root.path().join("project")
    }
    fn data(&self) -> PathBuf {
        self.root.path().join("data")
    }
    fn config(&self) -> PathBuf {
        self.root.path().join("claude")
    }
}

fn generate() -> Project {
    let fixture = Project {
        root: tempfile::tempdir().unwrap(),
    };
    for dir in [fixture.project(), fixture.data(), fixture.config()] {
        std::fs::create_dir(&dir).unwrap();
    }
    let project = fixture.project().canonicalize().unwrap();
    drop(start(&project, &fixture.data(), &fixture.config()));
    let db_dir = std::fs::read_dir(fixture.data().join("projects"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let db = rusqlite_open(&db_dir.join("project.db"));
    let mut rng = Rng(SEED);
    let bucket: String = project
        .to_string_lossy()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    let transcripts = fixture.config().join("projects").join(bucket);
    db.execute_batch("BEGIN").unwrap();
    for ws in 0..WORKSTREAMS {
        db.execute(
            "INSERT INTO nodes (kind, name, parent, ord) VALUES ('workstream', ?, NULL, ?)",
            rusqlite::params![format!("workstream {ws}"), ws as i64],
        )
        .unwrap();
    }
    for agent in 0..AGENTS {
        let id = rng.uuid();
        let size = if agent < BIG_TRANSCRIPTS {
            50_000_000
        } else {
            1_000_000 + (rng.next() % 4_000_000) as usize
        };
        transcript(
            &transcripts.join(format!("{id}.jsonl")),
            &id,
            size,
            &mut rng,
        );
        db.execute(
            "INSERT INTO nodes (kind, name, parent, ord, conversation_id, conversation_cwd)
                VALUES ('agent', ?, ?, ?, ?, ?)",
            rusqlite::params![
                format!("agent {agent}"),
                (agent % WORKSTREAMS) as i64 + 1,
                (agent / WORKSTREAMS) as i64,
                id,
                project.to_string_lossy(),
            ],
        )
        .unwrap();
    }
    for todo in 0..TODOS {
        db.execute(
            "INSERT INTO todos (title, body, created_at, pos) VALUES (?, ?, ?, ?)",
            rusqlite::params![
                format!("todo {todo} {}", rng.text(40)),
                rng.text(500),
                1_700_000_000 + todo as i64,
                todo as i64
            ],
        )
        .unwrap();
    }
    for pad in 0..PADS {
        db.execute(
            "INSERT INTO pads (key, name, text, updated_at) VALUES (?, ?, ?, ?)",
            rusqlite::params![
                format!("pad-{pad}"),
                format!("pad {pad}"),
                rng.text(5_000),
                1_700_000_000 + pad as i64
            ],
        )
        .unwrap();
    }
    let rail_changed =
        json!({"actor": {"kind": "user", "id": "you", "parent": null}, "kind": "rail-changed"});
    for _ in 0..EVENTS {
        db.execute(
            "INSERT INTO events (event) VALUES (?)",
            [rail_changed.to_string()],
        )
        .unwrap();
    }
    let history = rng.text(45_000);
    for change in 0..CHANGES_PER_TODO {
        db.execute(
            "INSERT INTO changes (todo, after_values, after_touch, changed_at, actor)
                SELECT id, ?, 0, ? + id, 'user' FROM todos",
            rusqlite::params![format!("{{\"body\":\"{history}\"}}"), change as i64],
        )
        .unwrap();
    }
    db.execute_batch("COMMIT").unwrap();
    db.pragma_update(None, "wal_checkpoint", "TRUNCATE")
        .unwrap();
    assert!(
        std::process::Command::new("sync")
            .status()
            .unwrap()
            .success(),
        "sync flushes the fixture"
    );
    fixture
}

fn rusqlite_open(path: &Path) -> rusqlite::Connection {
    let db = rusqlite::Connection::open(path).unwrap();
    db.pragma_update(None, "synchronous", "OFF").unwrap();
    db
}

fn p95(mut samples: Vec<Duration>) -> Duration {
    samples.sort();
    samples[(samples.len() * 95).div_ceil(100) - 1]
}

fn budget(metric: &str) -> f64 {
    let budgets: Value =
        serde_json::from_str(include_str!("../large-project-budgets.json")).unwrap();
    budgets[metric]["limit"].as_f64().unwrap()
}

fn allowlist() -> Vec<String> {
    let source = include_str!("../../../apps/desktop/src/state/connectedProject.ts");
    let set = source
        .split_once("const reads = new Set<RpcMethodName>([")
        .and_then(|(_, rest)| rest.split_once("]);"))
        .expect("the read allowlist")
        .0;
    set.split('"')
        .skip(1)
        .step_by(2)
        .map(str::to_owned)
        .collect()
}

fn unsampled(allowlist: &[String], declarations: &str, sampled: &[&str]) -> Vec<String> {
    allowlist
        .iter()
        .filter(|name| declarations.contains(&format!("\"{name}\": () =>")))
        .filter(|name| !sampled.contains(&name.as_str()))
        .cloned()
        .collect()
}

fn declarations() -> &'static str {
    include_str!("../../contracts/src/declarations.rs")
}

async fn sample(
    client: &rpc::Client,
    method: &str,
    params: Value,
) -> Result<Vec<Duration>, String> {
    let mut latencies = Vec::new();
    for _ in 0..CALLS {
        let started = Instant::now();
        if tokio::time::timeout(TIMEOUT, client.request(method, params.clone()))
            .await
            .is_err()
        {
            return Err(format!("{method} timed out after {TIMEOUT:?}"));
        }
        latencies.push(started.elapsed());
    }
    Ok(latencies)
}

async fn measure(
    daemon: &rupd_harness::Rupd,
    listings: usize,
    only: Option<&[String]>,
) -> Result<BTreeMap<String, f64>, String> {
    let missing = unsampled(&allowlist(), declarations(), &SAMPLED);
    if !missing.is_empty() {
        return Err(format!("read methods missing from the sample: {missing:?}"));
    }
    let client = rpc::Client::connect(&daemon.socket).await.unwrap();
    let tree = client.request("rail.tree", Value::Null).await.unwrap();
    let workstream = tree
        .as_array()
        .unwrap()
        .iter()
        .find(|node| node["kind"] == "workstream")
        .expect("a Workstream in the Rail")["id"]
        .clone();
    for method in SAMPLED {
        let _ = tokio::time::timeout(WARM_TIMEOUT, client.request(method, Value::Null)).await;
    }
    let stop = Arc::new(AtomicBool::new(false));
    let mut loads = Vec::new();
    for _ in 0..listings {
        let load = rpc::Client::connect(&daemon.socket).await.unwrap();
        let stop = stop.clone();
        loads.push(tokio::spawn(async move {
            while !stop.load(Ordering::Relaxed) {
                let _ = tokio::time::timeout(TIMEOUT, load.request("rail.tree", Value::Null)).await;
            }
        }));
    }
    let mut p95s = BTreeMap::new();
    let mut failures = Vec::new();
    let methods = SAMPLED
        .iter()
        .map(|method| (*method, Value::Null))
        .chain([(SET_AUTO, json!({"id": workstream, "auto": false}))])
        .filter(|(method, _)| only.is_none_or(|names| names.iter().any(|name| name == method)));
    for (method, params) in methods {
        match sample(&client, method, params).await {
            Ok(latencies) => {
                p95s.insert(method.to_owned(), p95(latencies).as_secs_f64() * 1000.0);
            }
            Err(failure) => failures.push(failure),
        }
    }
    stop.store(true, Ordering::Relaxed);
    for load in loads {
        let _ = load.await;
    }
    if failures.is_empty() {
        Ok(p95s)
    } else {
        Err(failures.join("\n"))
    }
}

fn confirmed_over(
    first: &BTreeMap<String, f64>,
    second: &BTreeMap<String, f64>,
    limit: f64,
) -> Vec<String> {
    second
        .iter()
        .filter(|(method, ms)| **ms >= limit && first.get(*method).is_some_and(|ms| *ms >= limit))
        .map(|(method, ms)| format!("{method} p95 {ms:.1} ms, over {limit} ms"))
        .collect()
}

async fn gate(metric: &str, listings: usize) {
    let fixture = generate();
    let daemon = start(
        &fixture.project().canonicalize().unwrap(),
        &fixture.data(),
        &fixture.config(),
    );
    let limit = budget(metric);
    let first = measure(&daemon, listings, None)
        .await
        .unwrap_or_else(|f| panic!("{f}"));
    let slow: Vec<String> = first
        .iter()
        .filter(|(_, ms)| **ms >= limit)
        .map(|(method, _)| method.clone())
        .collect();
    if slow.is_empty() {
        return;
    }
    let second = measure(&daemon, listings, Some(&slow))
        .await
        .unwrap_or_else(|f| panic!("{f}"));
    let failures = confirmed_over(&first, &second, limit);
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 6)]
async fn r5220_every_read_is_under_budget_alone() {
    gate("alone_p95_ms", 0).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 6)]
async fn r5220_every_read_is_under_budget_under_three_rail_listings() {
    gate("under_three_rail_listings_p95_ms", 3).await;
}

#[test]
fn r5220_an_unsampled_read_method_fails_the_gate() {
    let allowlist = allowlist();
    assert!(
        unsampled(&allowlist, declarations(), &SAMPLED).is_empty(),
        "the sample covers the allowlist"
    );
    let mut grown = allowlist;
    grown.push("todo.countAll".into());
    let declarations = format!("{}\n\"todo.countAll\": () => u32,", declarations());
    assert_eq!(
        unsampled(&grown, &declarations, &SAMPLED),
        ["todo.countAll"]
    );
}

const WORK_CALLS: usize = 20;
const READ_BYTES_TOLERANCE: u64 = 16 * 1024;
const READ_CALLS_TOLERANCE: u64 = 40;

#[derive(Debug, Clone, Copy, PartialEq)]
struct Work {
    rchar: u64,
    syscr: u64,
    children: usize,
}

fn proc_io(pid: u32) -> (u64, u64) {
    let io = std::fs::read_to_string(format!("/proc/{pid}/io")).unwrap();
    let field = |name: &str| {
        io.lines()
            .find_map(|line| line.strip_prefix(name)?.trim().parse::<u64>().ok())
            .unwrap()
    };
    (field("rchar:"), field("syscr:"))
}

fn child_count(pid: u32) -> usize {
    std::fs::read_dir("/proc")
        .unwrap()
        .filter_map(|entry| {
            let stat = std::fs::read_to_string(entry.ok()?.path().join("stat")).ok()?;
            let after_name = stat.rsplit_once(')')?.1;
            after_name.split_whitespace().nth(1)?.parse::<u32>().ok()
        })
        .filter(|parent| *parent == pid)
        .count()
}

async fn first_load(client: &rpc::Client, deadline: Instant, tick: &mut tokio::time::Interval) {
    while Instant::now() < deadline
        && client
            .request("mac.load", Value::Null)
            .await
            .unwrap()
            .is_null()
    {
        tick.tick().await;
    }
}

async fn settle(pid: u32, client: &rpc::Client) {
    let deadline = Instant::now() + WARM_TIMEOUT;
    let mut tick = tokio::time::interval(Duration::from_millis(500));
    first_load(client, deadline, &mut tick).await;
    let mut last = proc_io(pid).0;
    tick.reset();
    while Instant::now() < deadline {
        tick.tick().await;
        let now = proc_io(pid).0;
        if now == last {
            return;
        }
        last = now;
    }
}

async fn models_list_work(project: &Path, data: &Path, config: &Path) -> Work {
    let daemon = start(&project.canonicalize().unwrap(), data, config);
    let pid = daemon.child.id();
    let client = rpc::Client::connect(&daemon.socket).await.unwrap();
    tokio::time::timeout(WARM_TIMEOUT, client.request("models.list", Value::Null))
        .await
        .expect("models.list warm-up")
        .unwrap();
    settle(pid, &client).await;
    let (rchar, syscr) = proc_io(pid);
    let children = child_count(pid);
    for _ in 0..WORK_CALLS {
        tokio::time::timeout(TIMEOUT, client.request("models.list", Value::Null))
            .await
            .expect("models.list")
            .unwrap();
    }
    let (rchar_after, syscr_after) = proc_io(pid);
    Work {
        rchar: rchar_after - rchar,
        syscr: syscr_after - syscr,
        children: child_count(pid).saturating_sub(children),
    }
}

fn work_differences(small: Work, large: Work) -> Vec<String> {
    let mut out = Vec::new();
    if small.rchar.abs_diff(large.rchar) > READ_BYTES_TOLERANCE {
        out.push(format!(
            "models.list bytes read (rchar) differ: small {} vs large {}, tolerance {READ_BYTES_TOLERANCE}",
            small.rchar, large.rchar
        ));
    }
    if small.syscr.abs_diff(large.syscr) > READ_CALLS_TOLERANCE {
        out.push(format!(
            "models.list read calls (syscr) differ: small {} vs large {}, tolerance {READ_CALLS_TOLERANCE}",
            small.syscr, large.syscr
        ));
    }
    if small.children != large.children {
        out.push(format!(
            "models.list programs started differ: small {} vs large {}",
            small.children, large.children
        ));
    }
    out
}

#[tokio::test(flavor = "multi_thread", worker_threads = 6)]
async fn r12450a_models_list_work_is_the_same_on_a_small_and_a_large_project() {
    let small = tempfile::tempdir().unwrap();
    for dir in ["project", "data", "claude"] {
        std::fs::create_dir(small.path().join(dir)).unwrap();
    }
    let small_work = models_list_work(
        &small.path().join("project"),
        &small.path().join("data"),
        &small.path().join("claude"),
    )
    .await;
    let large = generate();
    let large_work = models_list_work(&large.project(), &large.data(), &large.config()).await;
    let differences = work_differences(small_work, large_work);
    assert!(differences.is_empty(), "{}", differences.join("\n"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn r12450a_settle_returns_only_after_the_daemon_has_read_the_mac_load() {
    let small = tempfile::tempdir().unwrap();
    for dir in ["project", "data", "claude"] {
        std::fs::create_dir(small.path().join(dir)).unwrap();
    }
    let daemon = start(
        &small.path().join("project").canonicalize().unwrap(),
        &small.path().join("data"),
        &small.path().join("claude"),
    );
    let client = rpc::Client::connect(&daemon.socket).await.unwrap();
    settle(daemon.child.id(), &client).await;
    assert!(
        !client
            .request("mac.load", Value::Null)
            .await
            .unwrap()
            .is_null(),
        "settle waited for the first reading"
    );
}

#[test]
fn r12450b_a_models_list_that_walks_the_project_fails_the_work_count() {
    let small = Work {
        rchar: 2_000,
        syscr: 60,
        children: 0,
    };
    let walking = Work {
        rchar: 2_000 + 300 * 4096,
        syscr: 60 + 300 * 20,
        children: 1,
    };
    assert!(work_differences(small, small).is_empty());
    let differences = work_differences(small, walking).join("\n");
    assert!(differences.contains("rchar) differ: small 2000 vs large 1230800"));
    assert!(differences.contains("syscr) differ: small 60 vs large 6060"));
    assert!(differences.contains("started differ: small 0 vs large 1"));
}

#[test]
fn r5355_one_slow_interval_does_not_fail_the_gate() {
    let first = BTreeMap::from([("models.list".to_owned(), 205.0)]);
    let second = BTreeMap::from([("models.list".to_owned(), 40.0)]);
    assert!(confirmed_over(&first, &second, 200.0).is_empty());
}

#[test]
fn r5355_a_regression_fails_in_both_samples() {
    let first = BTreeMap::from([("todo.list".to_owned(), 260.0)]);
    let second = BTreeMap::from([("todo.list".to_owned(), 250.0)]);
    assert_eq!(
        confirmed_over(&first, &second, 200.0),
        ["todo.list p95 250.0 ms, over 200 ms"]
    );
}
