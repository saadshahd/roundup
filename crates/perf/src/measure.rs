use std::collections::BTreeMap;
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::time::{Duration, Instant};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use rpc::{Client, OutputFrame};
use rusqlite::{Connection, OpenFlags};
use serde_json::{Value, json};
use sysinfo::{Pid, ProcessesToUpdate, System};
use tokio::process::{Child, Command};
use tokio::sync::broadcast;

const READY_WITHIN: Duration = Duration::from_secs(10);
const SETTLE: Duration = Duration::from_millis(500);
const WARMUP: usize = 100;
const TERMINALS: usize = 10;
const TREE_SIZES: [usize; 2] = [10, 40];

const IDLE_SETTLE: Duration = Duration::from_secs(1);
const IDLE_WINDOW: Duration = Duration::from_secs(4);

const HOOK_LOOP_CALLS: usize = 200;

pub type Sample = BTreeMap<String, f64>;

pub const METRICS: [&str; 14] = [
    "cold_plugin_materialization_ms",
    "cold_start_ms",
    "rss_extra_mb",
    "idle_writes",
    "idle_cpu_percent",
    "rail_tree_10_p95_ms",
    "rail_tree_40_p95_ms",
    "ping_p95_ms",
    "misspelt_search_p95_ms",
    "write_to_output_p95_ms",
    "terminal_write_p95_ms",
    "hook_loop_ms",
    "panel_click_p50_ms",
    "panel_click_p95_ms",
];

pub fn known_metric(name: &str) -> bool {
    METRICS.contains(&name)
}

pub(crate) fn ms(elapsed: Duration) -> f64 {
    elapsed.as_secs_f64() * 1000.0
}

pub fn percentile(mut values: Vec<f64>, p: f64) -> f64 {
    values.sort_by(f64::total_cmp);

    let rank = ((p * values.len() as f64).ceil() as usize).max(1) - 1;
    values.get(rank).copied().unwrap_or(f64::NAN)
}

pub fn field<'a>(value: &'a Value, key: &str) -> &'a Value {
    const NULL: &Value = &Value::Null;
    value.get(key).unwrap_or(NULL)
}

fn resident_mb(system: &mut System, pid: u32) -> io::Result<f64> {
    let pid = Pid::from_u32(pid);

    system.refresh_processes(ProcessesToUpdate::Some(&[pid]), true);

    system
        .process(pid)
        .map(|process| process.memory() as f64 / 1_048_576.0)
        .ok_or_else(|| io::Error::other("rupd is gone"))
}

#[derive(Debug, PartialEq)]
pub struct Idle {
    pub wrote: bool,
    pub cpu_percent: f64,
}

fn data_version(reader: &Connection) -> io::Result<i64> {
    reader
        .pragma_query_value(None, "data_version", |row| row.get(0))
        .map_err(io::Error::other)
}

fn cpu_ms(system: &mut System, pid: u32) -> io::Result<u64> {
    let pid = Pid::from_u32(pid);

    system.refresh_processes(ProcessesToUpdate::Some(&[pid]), true);

    system
        .process(pid)
        .map(|process| process.accumulated_cpu_time())
        .ok_or_else(|| io::Error::other("rupd is gone"))
}

pub async fn idle_window(pid: u32, db: &Path, window: Duration) -> io::Result<Idle> {
    let reader = Connection::open_with_flags(db, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(io::Error::other)?;
    let mut system = System::new();
    let started = Instant::now();
    let cpu_before = cpu_ms(&mut system, pid)?;
    let version = data_version(&reader)?;

    tokio::time::sleep(window).await;

    let wrote = data_version(&reader)? != version;
    let spent = cpu_ms(&mut system, pid)?.saturating_sub(cpu_before);

    Ok(Idle {
        wrote,
        cpu_percent: spent as f64 / ms(started.elapsed()) * 100.0,
    })
}

fn project_db(data: &Path) -> io::Result<std::path::PathBuf> {
    let mut found = std::fs::read_dir(data.join("projects"))?
        .map(|entry| entry.map(|entry| entry.path().join("project.db")))
        .collect::<io::Result<Vec<_>>>()?;

    match (found.pop(), found.is_empty()) {
        (Some(db), true) if db.exists() => Ok(db),
        _ => Err(io::Error::other(format!(
            "no single Project database under {}",
            data.display()
        ))),
    }
}

fn call_failed(method: &str, err: impl std::fmt::Display) -> io::Error {
    io::Error::other(format!("{method}: {err}"))
}

pub(crate) async fn ask(client: &Client, method: &str, params: Value) -> io::Result<Value> {
    client
        .request(method, params)
        .await
        .map_err(|err| call_failed(method, err))
}

async fn latencies(
    client: &Client,
    method: &str,
    params: Value,
    calls: usize,
) -> io::Result<Vec<f64>> {
    for _ in 0..WARMUP {
        ask(client, method, params.clone()).await?;
    }

    let mut taken = Vec::with_capacity(calls);

    for _ in 0..calls {
        let started = Instant::now();

        ask(client, method, params.clone()).await?;
        taken.push(ms(started.elapsed()));
    }

    Ok(taken)
}

async fn wait_for_output(
    output: &mut broadcast::Receiver<OutputFrame>,
    terminal: &str,
) -> io::Result<Instant> {
    loop {
        match output.recv().await {
            Ok(OutputFrame::Bytes(bytes)) if bytes.id == terminal => return Ok(Instant::now()),
            Ok(_) => {}
            Err(err) => return Err(io::Error::other(format!("the output connection: {err}"))),
        }
    }
}

async fn select_when_ready(
    client: &Client,
    events: &Client,
    output: &mut broadcast::Receiver<OutputFrame>,
    terminal: &str,
) -> io::Result<()> {
    let started = ask(events, "terminal.output", json!({ "id": terminal })).await?;
    let mut seen = field(&started, "offset")
        .as_u64()
        .ok_or_else(|| io::Error::other("terminal.output returned no offset"))?;
    let printed = loop {
        let screen = ask(client, "terminal.screen", json!({ "id": terminal })).await?;

        if field(&screen, "lines")
            .as_array()
            .is_some_and(|lines| lines.iter().any(|line| line == "ready"))
        {
            break field(&screen, "offset")
                .as_u64()
                .ok_or_else(|| io::Error::other("terminal.screen returned no offset"))?;
        }

        tokio::time::sleep(Duration::from_millis(1)).await;
    };

    while seen < printed {
        match output.recv().await {
            Ok(OutputFrame::Bytes(bytes)) if bytes.id == terminal => {
                seen = bytes.offset
                    + STANDARD
                        .decode(&bytes.data)
                        .map_err(|err| io::Error::other(format!("terminal.output: {err}")))?
                        .len() as u64;
            }
            Ok(_) => {}
            Err(err) => return Err(io::Error::other(format!("the output connection: {err}"))),
        }
    }

    Ok(())
}

pub async fn paced_writes(
    mut write: impl AsyncFnMut() -> io::Result<()>,
    mut echo: impl AsyncFnMut() -> io::Result<()>,
    calls: usize,
) -> io::Result<Vec<f64>> {
    let mut taken = Vec::with_capacity(WARMUP + calls);

    for _ in 0..WARMUP + calls {
        let started = Instant::now();

        write().await?;
        taken.push(ms(started.elapsed()));
        echo().await?;
    }

    taken.drain(..WARMUP);

    Ok(taken)
}

async fn write_to_output(
    writer: &Client,
    events: &mut broadcast::Receiver<OutputFrame>,
    terminal: &str,
    calls: usize,
) -> io::Result<Vec<f64>> {
    let params = json!({ "id": terminal, "data": "YQ==" });
    let mut taken = Vec::with_capacity(calls);

    for turn in 0..WARMUP + calls {
        let started = Instant::now();
        let (reply, seen) = tokio::join!(
            ask(writer, "terminal.write", params.clone()),
            wait_for_output(events, terminal)
        );

        reply?;

        if turn >= WARMUP {
            taken.push(ms(seen?.duration_since(started)));
        }
    }

    Ok(taken)
}

pub(crate) async fn first_ping(socket: &Path, child: &mut Child) -> io::Result<()> {
    let give_up = Instant::now() + READY_WITHIN;

    loop {
        if let Some(status) = child.try_wait()? {
            return Err(io::Error::other(format!(
                "rupd exited before it answered: {status}"
            )));
        }

        if let Ok(client) = Client::connect(socket).await
            && client.request("daemon.ping", Value::Null).await.is_ok()
        {
            return Ok(());
        }

        if Instant::now() > give_up {
            return Err(io::Error::other("rupd did not answer daemon.ping in time"));
        }

        tokio::time::sleep(Duration::from_millis(1)).await;
    }
}

pub async fn hook_calls(
    rup: &Path,
    socket: &Path,
    id: &str,
    attempt: &str,
    payloads: &[&Path],
    calls: usize,
) -> io::Result<Duration> {
    let started = Instant::now();

    for call in 0..calls {
        let payload = payloads
            .iter()
            .cycle()
            .nth(call)
            .ok_or_else(|| io::Error::other("no hook payloads"))?;
        let status = Command::new(rup)
            .args(["signal", id])
            .env("ROUNDUP_ATTEMPT", attempt)
            .env("RUPD_SOCKET", socket)
            .env("RUPQ_DIR", socket.with_file_name("rupq"))
            .stdin(std::fs::File::open(payload)?)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .await
            .map_err(|err| io::Error::other(format!("{}: {err}", rup.display())))?;

        if !status.success() {
            return Err(io::Error::other(format!("rup signal exited {status}")));
        }
    }

    Ok(started.elapsed())
}

async fn hook_loop_ms(rupd: &Path, rup: &Path) -> io::Result<f64> {
    let dir = tempfile::tempdir()?;
    let project = dir.path().join("project");
    std::fs::create_dir(&project)?;
    let socket = dir.path().join("rupd.sock");
    let claude = dir.path().join("fake-claude.sh");
    std::fs::write(
        &claude,
        "#!/bin/sh\nif [ \"$1\" = plugin ] && [ \"$2\" = test ]; then echo 'Q11 runtime hook closure: 1 pass'; exit 0; fi\nsleep 300\n",
    )?;
    std::fs::set_permissions(&claude, std::fs::Permissions::from_mode(0o755))?;
    let pre = dir.path().join("pre-tool-use.json");
    std::fs::write(&pre, r#"{"hook_event_name":"PreToolUse"}"#)?;
    let post = dir.path().join("post-tool-use.json");
    std::fs::write(&post, r#"{"hook_event_name":"PostToolUse"}"#)?;

    let (mut command, _home) = crate::launch::daemon(rupd, &project)?;
    let mut child = command
        .env("RUPD_SOCKET", &socket)
        .env(
            "ROUNDUP_DATA_DIR",
            std::path::absolute(dir.path().join("data"))?,
        )
        .env("CLAUDE_CONFIG_DIR", dir.path().join("claude-config"))
        .env("ROUNDUP_RUP_BIN", rup)
        .env("ROUNDUP_CLAUDE_BIN", &claude)
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .map_err(|err| io::Error::other(format!("{}: {err}", rupd.display())))?;

    let result = async {
        first_ping(&socket, &mut child).await?;

        let client = Client::connect(&socket).await?;
        let agent = ask(
            &client,
            "agent.spawn",
            json!({ "cwd": project.to_string_lossy(), "prompt": null, "parent": null }),
        )
        .await?;
        let id = field(&agent, "id")
            .as_str()
            .ok_or_else(|| io::Error::other("agent.spawn returned no id"))?;

        let elapsed = hook_calls(
            rup,
            &socket,
            id,
            field(&agent, "attempt")
                .as_str()
                .ok_or_else(|| io::Error::other("agent.spawn returned no Attempt"))?,
            &[&pre, &post],
            HOOK_LOOP_CALLS,
        )
        .await;
        ask(&client, "rail.remove", json!({ "id": id })).await?;

        Ok(ms(elapsed?))
    }
    .await;
    crate::launch::finish(dir, &mut child, false, result).await
}

const SEARCH_TODOS: usize = 3_000;
const SEARCH_WORDS_PER_TODO: usize = 120;
const SEARCH_LETTERS: usize = 9;
const SEARCH_DISCARDED: usize = 10;

fn pseudo_word(state: &mut u64) -> String {
    let mut word = String::new();
    for _ in 0..4 + (*state >> 60) as usize % 7 {
        *state = state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        word.push(char::from(b'a' + ((*state >> 33) % 26) as u8));
    }
    word
}

async fn misspelt_search_p95(client: &Client, db: &Path, calls: usize) -> io::Result<f64> {
    Ok(seeded_search_p95s(client, db, calls).await?.misspelt_p95)
}

pub struct SearchRun {
    pub matching_p95: f64,
    pub misspelt_p95: f64,
    pub matching_scans: u64,
    pub misspelt_scans: u64,
}

async fn nearest_word_scans(client: &Client) -> io::Result<u64> {
    let rows = ask(client, "daemon.busy", Value::Null).await?;
    Ok(rows
        .as_array()
        .into_iter()
        .flatten()
        .filter(|row| row["name"] == "nearest_word_scan")
        .filter_map(|row| row["calls"].as_u64())
        .sum())
}

async fn seeded_search_p95s(client: &Client, db: &Path, calls: usize) -> io::Result<SearchRun> {
    let mut state = 12298_u64;
    let mut writer = Connection::open(db).map_err(io::Error::other)?;
    let seeding = writer.transaction().map_err(io::Error::other)?;
    let mut seeded_word = String::new();
    for todo in 0..SEARCH_TODOS {
        let body: Vec<String> = (0..SEARCH_WORDS_PER_TODO)
            .map(|_| pseudo_word(&mut state))
            .collect();
        if let (0, Some(first)) = (todo, body.first()) {
            seeded_word = first.clone();
        }
        seeding
            .execute(
                "INSERT INTO todos (title, body, created_at, pos) VALUES (?, ?, ?, ?)",
                rusqlite::params![
                    format!("seed {todo}"),
                    body.join(" "),
                    1_700_000_000 + todo as i64,
                    todo as i64
                ],
            )
            .map_err(io::Error::other)?;
    }
    seeding.commit().map_err(io::Error::other)?;

    let mut matching = Vec::with_capacity(calls);
    let mut taken = Vec::with_capacity(calls);
    let (mut matching_scans, mut misspelt_scans) = (0, 0);
    let mut typed = String::new();
    for call in 0..calls + SEARCH_DISCARDED {
        if call % SEARCH_LETTERS == 0 {
            typed = format!("{}q", pseudo_word(&mut state)).repeat(2);
        }
        let query: String = typed.chars().take(4 + call % SEARCH_LETTERS).collect();
        let before = nearest_word_scans(client).await?;
        let started = Instant::now();
        ask(client, "search.find", json!({ "query": query })).await?;
        if call >= SEARCH_DISCARDED {
            taken.push(ms(started.elapsed()));
        }
        let middle = nearest_word_scans(client).await?;
        let started = Instant::now();
        ask(client, "search.find", json!({ "query": seeded_word })).await?;
        if call >= SEARCH_DISCARDED {
            matching.push(ms(started.elapsed()));
        }
        let after = nearest_word_scans(client).await?;
        misspelt_scans += middle - before;
        matching_scans += after - middle;
    }
    Ok(SearchRun {
        matching_p95: percentile(matching, 0.95),
        misspelt_p95: percentile(taken, 0.95),
        matching_scans,
        misspelt_scans,
    })
}

pub async fn search_p95s(rupd: &Path, calls: usize) -> io::Result<SearchRun> {
    let dir = tempfile::tempdir()?;
    let project = dir.path().join("project");
    std::fs::create_dir(&project)?;
    let socket = dir.path().join("rupd.sock");
    let (mut command, _home) = crate::launch::daemon(rupd, &project)?;
    let mut child = command
        .env("RUPD_SOCKET", &socket)
        .env(
            "ROUNDUP_DATA_DIR",
            std::path::absolute(dir.path().join("data"))?,
        )
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true)
        .spawn()?;
    first_ping(&socket, &mut child).await?;
    let client = Client::connect(&socket).await?;
    seeded_search_p95s(&client, &project_db(&dir.path().join("data"))?, calls).await
}

pub async fn one_run(
    rupd: &Path,
    rup: &Path,
    calls: usize,
    stderr: std::process::Stdio,
    only: Option<&str>,
) -> io::Result<Sample> {
    if calls == 0 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "calls must be positive",
        ));
    }
    let dir = tempfile::tempdir()?;
    let project = dir.path().join("project");
    std::fs::create_dir(&project)?;
    let socket = dir.path().join("rupd.sock");
    let cwd = project.to_string_lossy().into_owned();
    let want = |name: &str| only.is_none_or(|picked| picked == name);
    let mut sample = Sample::new();

    if want("cold_plugin_materialization_ms") {
        let plugins = tempfile::tempdir()?;
        let started = Instant::now();
        let bundle =
            agents::claude_code::plugins::materialize(plugins.path()).map_err(io::Error::other)?;
        let elapsed = started.elapsed();
        bundle.validate().map_err(io::Error::other)?;
        sample.insert("cold_plugin_materialization_ms".into(), ms(elapsed));
    }

    let started = Instant::now();
    let (mut command, _home) = crate::launch::daemon(rupd, &project)?;
    let mut child = command
        .env("RUPD_SOCKET", &socket)
        .env(
            "ROUNDUP_DATA_DIR",
            std::path::absolute(dir.path().join("data"))?,
        )
        .stdin(std::process::Stdio::null())
        .stderr(stderr)
        .kill_on_drop(true)
        .spawn()
        .map_err(|err| io::Error::other(format!("{}: {err}", rupd.display())))?;

    let result = async {
    first_ping(&socket, &mut child).await?;
    if want("cold_start_ms") {
        sample.insert("cold_start_ms".into(), ms(started.elapsed()));
    }

    let pid = child
        .id()
        .ok_or_else(|| io::Error::other("rupd has no pid"))?;
    let mut system = System::new();
    let client = Client::connect(&socket).await?;

    if want("rss_extra_mb") {
        tokio::time::sleep(SETTLE).await;

        let idle = resident_mb(&mut system, pid)?;

        for _ in 0..TERMINALS {
            ask(
                &client,
                "terminal.spawn",
                json!({ "cwd": cwd, "command": null, "env": {}, "cols": 80, "rows": 24 }),
            )
            .await?;
        }

        tokio::time::sleep(SETTLE).await;
        sample.insert("rss_extra_mb".into(), resident_mb(&mut system, pid)? - idle);
    }

    if want("idle_writes") || want("idle_cpu_percent") {
        tokio::time::sleep(IDLE_SETTLE).await;

        let quiet = idle_window(pid, &project_db(&dir.path().join("data"))?, IDLE_WINDOW).await?;

        if want("idle_writes") {
            sample.insert("idle_writes".into(), f64::from(u8::from(quiet.wrote)));
        }
        if want("idle_cpu_percent") {
            sample.insert("idle_cpu_percent".into(), quiet.cpu_percent);
        }
    }

    let sizes: Vec<usize> = TREE_SIZES
        .into_iter()
        .filter(|size| want(&format!("rail_tree_{size}_p95_ms")))
        .collect();
    let mut nodes = 0;
    for size in sizes {
        for index in nodes..size {
            ask(
                &client,
                "rail.createWorkstream",
                json!({ "name": format!("g{index}"), "parent": null }),
            )
            .await?;
        }

        nodes = size;
        sample.insert(
            format!("rail_tree_{size}_p95_ms"),
            percentile(
                latencies(&client, "rail.tree", Value::Null, calls).await?,
                0.95,
            ),
        );
    }

    if want("misspelt_search_p95_ms") {
        sample.insert(
            "misspelt_search_p95_ms".into(),
            misspelt_search_p95(&client, &project_db(&dir.path().join("data"))?, calls).await?,
        );
    }

    if want("ping_p95_ms") {
        sample.insert(
            "ping_p95_ms".into(),
            percentile(
                latencies(&client, "daemon.ping", Value::Null, calls).await?,
                0.95,
            ),
        );
    }

    if want("write_to_output_p95_ms") || want("terminal_write_p95_ms") {
    let mut selected = Client::connect(&socket).await?;
    let mut events = selected
        .take_output()
        .ok_or_else(|| io::Error::other("the output connection was already taken"))?;

    let echo = ask(
        &client,
        "terminal.spawn",
        json!({ "cwd": cwd, "command": ["/bin/sh", "-c", "stty raw -echo; echo ready; exec cat"], "env": {}, "cols": 80, "rows": 24 }),
    )
    .await?;
    let terminal = field(&echo, "id")
        .as_str()
        .ok_or_else(|| io::Error::other("terminal.spawn returned no id"))?;

    select_when_ready(&client, &selected, &mut events, terminal).await?;

    if want("write_to_output_p95_ms") {
        sample.insert(
            "write_to_output_p95_ms".into(),
            percentile(
                write_to_output(&client, &mut events, terminal, calls).await?,
                0.95,
            ),
        );
    }

    let params = json!({ "id": terminal, "data": "YQ==" });

    if want("terminal_write_p95_ms") {
        sample.insert(
            "terminal_write_p95_ms".into(),
            percentile(
                paced_writes(
                    async || {
                        ask(&client, "terminal.write", params.clone())
                            .await
                            .map(drop)
                    },
                    async || wait_for_output(&mut events, terminal).await.map(drop),
                    calls,
                )
                .await?,
                0.95,
            ),
        );
    }
    }

    if want("hook_loop_ms") {
        sample.insert("hook_loop_ms".into(), hook_loop_ms(rupd, rup).await?);
    }

    if want("panel_click_p50_ms") || want("panel_click_p95_ms") {
        let clicks = crate::panel_click::click_latencies(
            rupd,
            crate::panel_click::CLICKS,
            crate::panel_click::DISCARDED,
        )
        .await?;
        if want("panel_click_p50_ms") {
            sample.insert("panel_click_p50_ms".into(), percentile(clicks.clone(), 0.5));
        }
        if want("panel_click_p95_ms") {
            sample.insert("panel_click_p95_ms".into(), percentile(clicks, 0.95));
        }
    }

    Ok(sample)
    }.await;
    crate::launch::finish(dir, &mut child, false, result).await
}

pub mod flood {
    use rpc::{Client, OutputFrame};
    use serde::{Deserialize, Serialize};
    use serde_json::{Value, json};
    use std::{collections::BTreeMap, sync::Arc, sync::Mutex, time::Duration};
    use tokio::{
        net::UnixListener,
        sync::broadcast::error::{RecvError, TryRecvError},
        time::timeout,
    };

    type Error = Box<dyn std::error::Error + Send + Sync>;

    #[derive(Debug, Default, Serialize, Deserialize)]
    pub struct Observation {
        pub capacity: usize,
        pub chunks: BTreeMap<String, usize>,
        pub markers_emitted: Vec<String>,
        pub markers_received: Vec<String>,
        pub output_gaps: usize,
        pub intake_lagged: u64,
        pub lagged: u64,
        pub lag_errors: usize,
        pub cleaned_up: bool,
        pub stopped: usize,
        pub error: Option<String>,
    }

    impl Observation {
        pub fn passed(&self) -> bool {
            self.error.is_none()
                && self.cleaned_up
                && self.stopped == 10
                && self.capacity > 2
                && self.chunks.len() == 10
                && self.chunks.values().all(|n| *n > self.capacity)
                && self.markers_emitted.len() == 2
                && self.markers_emitted == self.markers_received
                && self.lagged == 0
                && self.lag_errors == 0
        }
    }

    const FLOOD_WRITES: usize = 2000;

    async fn call(client: &Client, method: &str, params: Value) -> Result<Value, Error> {
        Ok(timeout(Duration::from_secs(10), client.request(method, params)).await??)
    }

    async fn stopped(client: &Client, chunks: &BTreeMap<String, usize>) -> Result<usize, Error> {
        timeout(Duration::from_secs(10), async {
            loop {
                let list = call(client, "terminal.list", Value::Null).await?;
                let list = list.as_array().ok_or("missing shutdown Terminal list")?;
                let mut done = 0;
                for id in chunks.keys() {
                    let terminal = list
                        .iter()
                        .find(|t| t["id"] == *id)
                        .ok_or("missing shutdown Terminal")?;
                    if terminal["running"] == false {
                        done += 1;
                    }
                }
                if done == chunks.len() && list.iter().all(|t| t["running"] == false) {
                    return Ok(done);
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await?
    }

    pub async fn observe(bound: Duration) -> Observation {
        let mut report = Observation::default();
        let mut daemon = None;
        let mut server = None;
        let mut directory = None;
        let result = timeout(bound, async {
            let dir = tempfile::tempdir()?;
            let project = dir.path().join("project");
            std::fs::create_dir(&project)?;
            let (owner, watchers) = rupd::Daemon::open_project(&project, &dir.path().join("data"))?;
            let owner = Arc::new(owner);
            daemon = Some(Arc::clone(&owner));
            let socket = dir.path().join("daemon.sock");
            let listener = UnixListener::bind(&socket)?;
            directory = Some(dir);
            server = Some(tokio::spawn(rupd::serve(
                listener,
                Arc::clone(&owner),
                watchers,
            )));
            let client = Client::connect(&socket).await?;
            let rail = call(&client, "rail.createWorkstream", json!({"name":"flood"})).await?;
            for _ in 0..10 {
                let terminal = call(&client, "terminal.spawn", json!({
                    "cwd":project, "command":["/bin/sh","-c",format!("stty -echo; read -r start; i=0; while [ $i -lt {FLOOD_WRITES} ]; do echo flood; sleep 0.002; i=$((i+1)); done")],
                    "env":{},"cols":80,"rows":24
                })).await?;
                let id = crate::measure::field(&terminal, "id")
                    .as_str()
                    .ok_or("missing Terminal id")?
                    .to_owned();
                report.chunks.insert(id, 0);
            }
            let counted = Arc::new(Mutex::new(BTreeMap::<String, (usize, usize, u64)>::new()));
            let mut collectors = tokio::task::JoinSet::new();
            for id in report.chunks.keys() {
                let mut selected = Client::connect(&socket).await?;
                let mut frames = selected.take_output().ok_or("output already taken")?;
                call(&selected, "terminal.output", json!({"id":id})).await?;
                counted
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .insert(id.clone(), (0, 0, 0));
                let (id, counted) = (id.clone(), Arc::clone(&counted));
                collectors.spawn(async move {
                    let _selected = selected;
                    loop {
                        let frame = frames.recv().await;
                        let mut counters = counted
                            .lock()
                            .unwrap_or_else(std::sync::PoisonError::into_inner);
                        let (chunks, gaps, lagged) = counters.entry(id.clone()).or_default();
                        match frame {
                            Ok(OutputFrame::Bytes(bytes)) if bytes.id == id => *chunks += 1,
                            Ok(OutputFrame::Bytes(_)) => {}
                            Ok(OutputFrame::Gap(_)) => *gaps += 1,
                            Err(RecvError::Lagged(n)) => *lagged += n,
                            Err(RecvError::Closed) => return,
                        }
                    }
                });
            }
            let (mut receiver, capacity) = owner.subscribe();
            report.capacity = capacity;
            if capacity <= 2 {
                return Err::<(), Error>("two Rail markers must be below Bus capacity".into());
            }
            for identity in ["flood-paused-0", "flood-paused-1"] {
                call(
                    &client,
                    "rail.rename",
                    json!({"id":crate::measure::field(&rail, "id"),"name":identity}),
                )
                .await?;
                report.markers_emitted.push(identity.into());
            }
            for id in report.chunks.keys() {
                call(&client, "terminal.write", json!({"id":id,"data":"Z28K"})).await?;
            }
            loop {
                {
                    let counters = counted
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                    for (id, (chunks, _, _)) in counters.iter() {
                        report.chunks.insert(id.clone(), *chunks);
                    }
                    report.output_gaps = counters.values().map(|c| c.1).sum();
                    report.intake_lagged = counters.values().map(|c| c.2).sum();
                }
                if report.chunks.values().all(|n| *n > capacity) {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
            owner.stop_terminals().await?;
            stopped(&client, &report.chunks).await?;
            collectors.abort_all();
            loop {
                match receiver.try_recv() {
                    Ok(event) => match event.data {
                        contracts::EventData::RailChanged
                            if event.actor.kind == contracts::ActorKind::User =>
                        {
                            if let Some(next) =
                                report.markers_emitted.get(report.markers_received.len())
                            {
                                report.markers_received.push(next.clone())
                            }
                        }
                        _ => {}
                    },
                    Err(TryRecvError::Lagged(n)) => {
                        report.lagged += n;
                        report.lag_errors += 1;
                    }
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Closed) => return Err("Rail receiver closed".into()),
                }
            }
            Ok(())
        })
        .await;
        report.error = match result {
            Ok(Ok(())) => None,
            Ok(Err(error)) => Some(error.to_string()),
            Err(_) => Some("flood observation timed out before complete collection".into()),
        };
        if let Some(owner) = daemon {
            match timeout(Duration::from_secs(10), owner.stop_terminals()).await {
                Ok(Ok(())) => {
                    let verify = timeout(Duration::from_secs(10), async {
                        let dir = directory.as_ref().ok_or("missing fixture directory")?;
                        let client = Client::connect(&dir.path().join("daemon.sock")).await?;
                        stopped(&client, &report.chunks).await
                    })
                    .await;
                    match verify {
                        Ok(Ok(stopped)) => {
                            report.stopped = stopped;
                            report.cleaned_up = true;
                        }
                        other => {
                            report.error = Some(format!(
                                "{:?}; shutdown verification failed: {other:?}",
                                report.error
                            ))
                        }
                    }
                }
                result => {
                    report.error = Some(format!("{:?}; cleanup failed: {result:?}", report.error))
                }
            }
        } else {
            report.cleaned_up = true;
        }
        if let Some(task) = server {
            task.abort();
            let _ = task.await;
        }
        if !report.cleaned_up {
            if let Some(dir) = directory {
                let path = dir.keep();
                report.error = Some(format!(
                    "{:?}; retained fixture data at {}",
                    report.error,
                    path.display()
                ));
            }
        } else {
            drop(directory);
        }
        report
    }
}
