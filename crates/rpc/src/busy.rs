//! What the Daemon did since it started: per RPC method and per periodic pass, a call count, the
//! wall-clock time spent (waits included) and the CPU time used (CB8787a): the CPU of the thread
//! that ran the call, plus that of each child the call waited for through `output` (CB8787b). The
//! registry is one process-wide table of atomics; a request takes only the table's read lock, and
//! the write lock once per name.

use std::cell::RefCell;
use std::collections::HashMap;
use std::future::{Future, poll_fn};
use std::io::{self, Read};
use std::path::Path;
use std::pin::pin;
pub use std::process::Command;
use std::process::{Output, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock, RwLock};
use std::thread::{self, ThreadId};
use std::time::Instant;
pub use tokio::process::Command as AsyncCommand;

use rustix::time::{ClockId, clock_gettime};
use wait4::Wait4;

use contracts::common::{BusyKind, BusyRow};

#[derive(Default)]
struct Counter {
    calls: AtomicU64,
    nanos: AtomicU64,
    cpu_nanos: AtomicU64,
}

type Table = RwLock<HashMap<(BusyKind, String), Arc<Counter>>>;

fn table() -> &'static Table {
    static TABLE: OnceLock<Table> = OnceLock::new();
    TABLE.get_or_init(Table::default)
}

fn counter(kind: BusyKind, name: &str) -> Arc<Counter> {
    let key = (kind, name.to_owned());
    if let Some(found) = table().read().unwrap_or_else(|e| e.into_inner()).get(&key) {
        return Arc::clone(found);
    }
    let mut write = table().write().unwrap_or_else(|e| e.into_inner());
    Arc::clone(write.entry(key).or_default())
}

/// CPU nanoseconds of every waited child, whichever call ran it.
static CHILD_NANOS: AtomicU64 = AtomicU64::new(0);

thread_local! {
    /// The counter of the scoped call being polled on this thread, which `output` adds a child's CPU to.
    static CURRENT: RefCell<Option<Arc<Counter>>> = const { RefCell::new(None) };
}

fn thread_cpu_nanos() -> u64 {
    let now = clock_gettime(ClockId::ThreadCPUTime);
    u64::try_from(now.tv_sec)
        .unwrap_or_default()
        .saturating_mul(1_000_000_000)
        .saturating_add(u64::try_from(now.tv_nsec).unwrap_or_default())
}

/// Counts one call of `name` when dropped, with the time since `start` returned it. A guard counts
/// the CPU of its own thread; it takes none from a drop on another thread, so a call that awaits
/// runs inside `method_scope`.
pub struct Busy {
    counter: Arc<Counter>,
    began: Instant,
    cpu: (ThreadId, u64),
}

/// Start timing one call of an RPC method.
pub fn method(name: &str) -> Busy {
    start(BusyKind::Method, name)
}

/// Start timing one run of a periodic pass.
pub fn pass(name: &str) -> Busy {
    start(BusyKind::Pass, name)
}

fn start(kind: BusyKind, name: &str) -> Busy {
    Busy {
        counter: counter(kind, name),
        began: Instant::now(),
        cpu: (thread::current().id(), thread_cpu_nanos()),
    }
}

/// Run `fut` as one call of an RPC method, counting the CPU of every stretch on the thread that polled it.
pub async fn method_scope<F: Future>(name: &str, fut: F) -> F::Output {
    scoped(BusyKind::Method, name, fut).await
}

async fn scoped<F: Future>(kind: BusyKind, name: &str, fut: F) -> F::Output {
    let counter = counter(kind, name);
    let began = Instant::now();
    let mut fut = pin!(fut);
    let out = poll_fn(|cx| {
        let before = thread_cpu_nanos();
        let outer = CURRENT.replace(Some(Arc::clone(&counter)));
        let polled = fut.as_mut().poll(cx);
        CURRENT.set(outer);
        counter
            .cpu_nanos
            .fetch_add(thread_cpu_nanos().saturating_sub(before), Ordering::Relaxed);
        polled
    })
    .await;
    record(&counter, began);
    out
}

fn record(counter: &Counter, began: Instant) {
    let nanos = u64::try_from(began.elapsed().as_nanos()).unwrap_or(u64::MAX);
    counter.calls.fetch_add(1, Ordering::Relaxed);
    // A call that ran is never read as no time.
    counter.nanos.fetch_add(nanos.max(1), Ordering::Relaxed);
}

/// The only place a Daemon crate builds a child process (CS8908b); `output` counts the ones it waits for.
pub fn command(program: impl AsRef<std::ffi::OsStr>) -> Command {
    Command::new(program)
}

/// `command` for a child the Daemon's runtime waits for.
pub fn async_command(program: impl AsRef<std::ffi::OsStr>) -> AsyncCommand {
    AsyncCommand::new(program)
}

/// The kind a child is counted under: its program and first subcommand (`git status`, `wt list`, `ps`).
fn spawn_kind(command: &Command) -> String {
    let program = Path::new(command.get_program())
        .file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    let sub = command.get_args().map(|a| a.to_string_lossy()).find(|a| {
        a.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
            && !a.contains(['/', '=', '.', ' '])
    });
    match sub {
        Some(sub) => format!("{program} {sub}"),
        None => program,
    }
}

/// Run `command` to its end like `Command::output`, and add the child's user and system CPU time
/// (`wait4` rusage) to the scoped call that is running it and to the `spawn` row of its kind. Every
/// spawn site that waits goes through here; a child that fails to start or exits non-zero still counts.
pub fn output(command: &mut Command) -> io::Result<Output> {
    output_with_stdin(command.stdin(Stdio::null()))
}

/// `output` for a child whose stdin the caller has already set.
pub fn output_with_stdin(command: &mut Command) -> io::Result<Output> {
    let row = counter(BusyKind::Spawn, &spawn_kind(command));
    let began = Instant::now();
    let out = run(command, &row);
    record(&row, began);
    out
}

/// Count a child the caller waits for itself (a deadline, a process group): one call and its wall
/// time on the `spawn` row of its kind. Its CPU is not read, since only `output` reaps with rusage.
pub fn counted<T>(command: &mut Command, run: impl FnOnce(&mut Command) -> T) -> T {
    let row = counter(BusyKind::Spawn, &spawn_kind(command));
    let began = Instant::now();
    let out = run(command);
    record(&row, began);
    out
}

fn run(command: &mut Command, row: &Counter) -> io::Result<Output> {
    let mut child = command
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let mut stderr = child.stderr.take();
    let (stdout, used, errors) = thread::scope(|scope| {
        let errors = scope.spawn(move || {
            let mut bytes = Vec::new();
            if let Some(pipe) = stderr.as_mut() {
                let _ = pipe.read_to_end(&mut bytes);
            }
            bytes
        });
        let mut stdout = Vec::new();
        let read = match child.stdout.take() {
            Some(mut pipe) => pipe.read_to_end(&mut stdout).map(drop),
            None => Ok(()),
        };
        let used = read.and_then(|()| child.wait4());
        (stdout, used, errors.join().unwrap_or_default())
    });
    let used = used?;
    let cpu = used.rusage.utime + used.rusage.stime;
    let nanos = u64::try_from(cpu.as_nanos()).unwrap_or(u64::MAX);
    row.cpu_nanos.fetch_add(nanos, Ordering::Relaxed);
    CHILD_NANOS.fetch_add(nanos, Ordering::Relaxed);
    CURRENT.with_borrow(|current| {
        if let Some(counter) = current {
            counter.cpu_nanos.fetch_add(nanos, Ordering::Relaxed);
        }
    });
    Ok(Output {
        status: used.status,
        stdout,
        stderr: errors,
    })
}

impl Drop for Busy {
    fn drop(&mut self) {
        record(&self.counter, self.began);
        let (thread, at) = self.cpu;
        if thread::current().id() == thread {
            self.counter
                .cpu_nanos
                .fetch_add(thread_cpu_nanos().saturating_sub(at), Ordering::Relaxed);
        }
    }
}

/// The CPU time one thread has used, read by the Daemon from the OS and named by its spawner.
pub struct ThreadReading {
    pub name: String,
    pub cpu_ms: f64,
}

/// The thread kind a thread's name says: the runtime's workers, the watchers and the blocking pool.
pub fn thread_kind(name: &str) -> Option<BusyKind> {
    [
        ("worker", BusyKind::Runtime),
        ("watch", BusyKind::Watcher),
        ("notify", BusyKind::Watcher),
        ("blocking", BusyKind::Blocking),
    ]
    .into_iter()
    .find(|(word, _)| name.contains(word))
    .map(|(_, kind)| kind)
}

/// FC8936a: one row per thread kind, each thread's CPU counted in the kind that ran it, and `child` from `wait4` rusage. A thread of no known kind is counted as `runtime`, so no CPU sits in no row.
pub fn thread_rows(threads: &[ThreadReading], child_cpu_ms: f64, self_cpu_ms: f64) -> Vec<BusyRow> {
    let mut rows: Vec<BusyRow> = [
        BusyKind::Runtime,
        BusyKind::Watcher,
        BusyKind::Blocking,
        BusyKind::Child,
    ]
    .into_iter()
    .map(|kind| BusyRow {
        name: format!("{kind:?}").to_lowercase(),
        kind,
        calls: 0,
        wall_ms: 0.0,
        cpu_ms: if kind == BusyKind::Child {
            child_cpu_ms
        } else {
            0.0
        },
    })
    .collect();
    for thread in threads {
        let kind = thread_kind(&thread.name).unwrap_or(BusyKind::Runtime);
        if let Some(row) = rows.iter_mut().find(|row| row.kind == kind) {
            row.cpu_ms += thread.cpu_ms;
            row.calls += 1;
        }
    }
    // CPU of threads that have exited, or that the OS cannot list, is no thread's: the workers own it.
    let listed: f64 = threads.iter().map(|thread| thread.cpu_ms).sum();
    if let Some(row) = rows.iter_mut().find(|row| row.kind == BusyKind::Runtime) {
        row.cpu_ms += (self_cpu_ms - listed).max(0.0);
    }
    rows
}

/// The CPU time of this process's own threads, read per thread from `/proc`; empty where the OS lists none.
#[cfg(target_os = "linux")]
fn os_threads() -> Vec<ThreadReading> {
    let ticks = rustix::param::clock_ticks_per_second() as f64;
    let Ok(tasks) = std::fs::read_dir("/proc/self/task") else {
        return Vec::new();
    };
    tasks
        .flatten()
        .filter_map(|task| {
            let stat = std::fs::read_to_string(task.path().join("stat")).ok()?;
            let (head, rest) = stat.rsplit_once(')')?;
            let name = head.split_once('(')?.1.to_owned();
            let mut fields = rest.split_whitespace().skip(11);
            let user: f64 = fields.next()?.parse().ok()?;
            let system: f64 = fields.next()?.parse().ok()?;
            Some(ThreadReading {
                name,
                cpu_ms: (user + system) / ticks * 1e3,
            })
        })
        .collect()
}

/// BT9027a: one `proc_threadinfo` as a reading: its `pthread` name, and user plus system nanoseconds as ms.
#[cfg_attr(not(any(test, target_vendor = "apple")), allow(dead_code))]
fn thread_info_reading(
    name: &[std::os::raw::c_char],
    user_ns: u64,
    system_ns: u64,
) -> ThreadReading {
    let bytes: Vec<u8> = name
        .iter()
        .take_while(|&&c| c != 0)
        .map(|&c| c as u8)
        .collect();
    ThreadReading {
        name: String::from_utf8_lossy(&bytes).into_owned(),
        cpu_ms: user_ns.saturating_add(system_ns) as f64 / 1e6,
    }
}

/// Lists this process's threads through `proc_pidinfo`; a failed list is no threads, and a thread that exited since is skipped.
#[cfg(target_vendor = "apple")]
fn os_threads() -> Vec<ThreadReading> {
    use libproc::proc_pid::{ListThreads, listpidinfo, pidinfo};
    use libproc::task_info::TaskInfo;
    use libproc::thread_info::ThreadInfo;
    let pid = std::process::id() as i32;
    let Ok(task) = pidinfo::<TaskInfo>(pid, 0) else {
        return Vec::new();
    };
    // Threads may start between the count and the list; slack keeps them.
    let max = usize::try_from(task.pti_threadnum).unwrap_or(0) + 16;
    let Ok(ids) = listpidinfo::<ListThreads>(pid, max) else {
        return Vec::new();
    };
    ids.into_iter()
        .filter_map(|id| pidinfo::<ThreadInfo>(pid, id).ok())
        .map(|info| thread_info_reading(&info.pth_name, info.pth_user_time, info.pth_system_time))
        .collect()
}

#[cfg(not(any(target_os = "linux", target_vendor = "apple")))]
fn os_threads() -> Vec<ThreadReading> {
    Vec::new()
}

fn self_cpu_ms() -> f64 {
    let now = clock_gettime(ClockId::ProcessCPUTime);
    now.tv_sec as f64 * 1e3 + now.tv_nsec as f64 / 1e6
}

/// The thread-kind rows of this Daemon since it started (FC8936a).
fn kind_rows() -> Vec<BusyRow> {
    let child_ms = CHILD_NANOS.load(Ordering::Relaxed) as f64 / 1e6;
    thread_rows(&os_threads(), child_ms, self_cpu_ms())
}

/// Whether `rows` sum to at least 90% of the process CPU-time delta over the same window.
pub fn covers_ninety_percent(rows: &[BusyRow], process_cpu_ms: f64) -> bool {
    rows.iter().map(|row| row.cpu_ms).sum::<f64>() >= 0.9 * process_cpu_ms
}

/// Every counter and the thread-kind rows, busiest first; a tie goes by name.
pub fn snapshot() -> Vec<BusyRow> {
    let mut rows: Vec<BusyRow> = table()
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .map(|((kind, name), c)| BusyRow {
            name: name.clone(),
            kind: *kind,
            calls: c.calls.load(Ordering::Relaxed),
            wall_ms: c.nanos.load(Ordering::Relaxed) as f64 / 1e6,
            cpu_ms: c.cpu_nanos.load(Ordering::Relaxed) as f64 / 1e6,
        })
        .collect();
    rows.extend(kind_rows());
    rows.sort_by(|a, b| {
        b.wall_ms
            .total_cmp(&a.wall_ms)
            .then_with(|| a.name.cmp(&b.name))
    });
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cpu_ms(name: &str) -> f64 {
        snapshot()
            .into_iter()
            .find(|r| r.name == name)
            .unwrap()
            .cpu_ms
    }

    #[tokio::test]
    async fn cb8787b_a_waited_child_adds_its_cpu_time() {
        let spin =
            "import time\nt = time.process_time()\nwhile time.process_time() - t < 0.2: pass";
        method_scope("cb8787b_spin", async {
            output(Command::new("python3").args(["-c", spin])).unwrap()
        })
        .await;
        method_scope("cb8787b_sleep", async {
            output(Command::new("sleep").arg("0.2")).unwrap()
        })
        .await;
        let (spun, slept) = (cpu_ms("cb8787b_spin"), cpu_ms("cb8787b_sleep"));
        assert!(spun >= 160.0, "a spinning child adds {spun} ms");
        assert!(slept < 5.0, "a sleeping child adds {slept} ms");
    }

    fn spawn_row(name: &str) -> BusyRow {
        snapshot()
            .into_iter()
            .find(|r| r.kind == BusyKind::Spawn && r.name == name)
            .unwrap()
    }

    #[test]
    fn cs8908a_spawn_row_counts_calls_wall_and_child_cpu() {
        let spin =
            "import time\nt = time.process_time()\nwhile time.process_time() - t < 0.2: pass";
        output(Command::new("python3").args(["-c", spin])).unwrap();
        output(Command::new("sleep").arg("0.2")).unwrap();
        let (spun, slept) = (spawn_row("python3"), spawn_row("sleep"));
        assert_eq!((spun.calls, slept.calls), (1, 1));
        assert!(
            spun.cpu_ms >= 160.0,
            "a spinning child adds {} ms",
            spun.cpu_ms
        );
        assert!(
            slept.cpu_ms < 5.0,
            "a sleeping child adds {} ms",
            slept.cpu_ms
        );
        assert!(slept.wall_ms >= 190.0);
    }

    #[test]
    fn cs8908a_spawn_row_counts_a_child_that_fails() {
        assert!(output(&mut Command::new("cs8908a-no-such-program")).is_err());
        assert_eq!(spawn_row("cs8908a-no-such-program").calls, 1);
        output(Command::new("sh").args(["-c", "exit 3"])).unwrap();
        assert_eq!(spawn_row("sh").calls, 1);
    }

    /// Production text of a source file: what precedes its inline `#[cfg(test)] mod … {` block.
    fn production_text(text: &str) -> &str {
        for (i, _) in text.match_indices("#[cfg(test)]") {
            let rest = text[i + 12..].trim_start();
            let rest = rest.strip_prefix("pub ").unwrap_or(rest);
            if rest.starts_with("mod ") && rest.lines().next().is_some_and(|l| l.ends_with('{')) {
                return &text[..i];
            }
        }
        text
    }

    fn rust_files(dir: &Path, out: &mut Vec<std::path::PathBuf>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            if path.is_dir() {
                if name != "tests" && name != "evidence" && name != "import_tests" {
                    rust_files(&path, out);
                }
            } else if name.ends_with(".rs")
                && !name.ends_with("tests.rs")
                && !name.ends_with("_tests.rs")
                && name != "fixtures.rs"
            {
                out.push(path);
            }
        }
    }

    #[test]
    fn cs8908b_command_is_spawned_only_by_the_helper() {
        let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let mut found = Vec::new();
        for name in ["agents", "rup", "messages", "terminal", "todos"] {
            let name = if name == "rup" {
                "rup".to_owned() + "d"
            } else {
                name.to_owned()
            };
            let mut files = Vec::new();
            rust_files(&crates.join(name).join("src"), &mut files);
            for file in files {
                let text = std::fs::read_to_string(&file).unwrap();
                for (n, line) in production_text(&text).lines().enumerate() {
                    let code = line.trim_start();
                    if code.starts_with("//") {
                        continue;
                    }
                    if code.contains("Command::new") || code.contains("std::process::Command") {
                        found.push(format!("{}:{}", file.display(), n + 1));
                    }
                }
            }
        }
        assert!(
            found.is_empty(),
            "spawn through rpc::busy::command: {found:#?}"
        );
    }

    #[test]
    fn cs8908a_a_child_the_caller_waits_for_counts_one_call() {
        let mut command = Command::new("sleep");
        command.arg("0.1");
        counted(&mut command, |c| c.spawn().unwrap().wait().unwrap());
        let row = spawn_row("sleep");
        assert_eq!(row.calls, 1);
        assert!(row.wall_ms >= 90.0);
    }

    #[test]
    fn a_child_is_named_by_program_and_subcommand() {
        let mut git = Command::new("/usr/bin/git");
        git.args(["-C", "/tmp/x", "-c", "a=b", "status", "--porcelain"]);
        assert_eq!(spawn_kind(&git), "git status");
        assert_eq!(spawn_kind(&Command::new("ps")), "ps");
    }

    #[test]
    fn fc8936a_the_snapshot_carries_a_row_per_thread_kind_covering_the_process() {
        let spun = thread_cpu_nanos();
        while thread_cpu_nanos() - spun < 100_000_000 {}
        let rows = snapshot();
        for kind in [
            BusyKind::Runtime,
            BusyKind::Watcher,
            BusyKind::Blocking,
            BusyKind::Child,
        ] {
            assert!(rows.iter().any(|row| row.kind == kind), "no {kind:?} row");
        }
        let kinds: f64 = rows
            .iter()
            .filter(|row| {
                !matches!(
                    row.kind,
                    BusyKind::Method | BusyKind::Pass | BusyKind::Spawn
                )
            })
            .map(|row| row.cpu_ms)
            .sum();
        let process = self_cpu_ms();
        assert!(
            kinds >= 90.0,
            "the rows hold {kinds:.1} ms of the 100 ms spun"
        );
        assert!(
            covers_ninety_percent(&rows_of_kinds(&rows), process),
            "the rows hold {kinds:.1} ms of {process:.1} ms of process CPU"
        );
    }

    fn rows_of_kinds(rows: &[BusyRow]) -> Vec<BusyRow> {
        rows.iter()
            .filter(|row| {
                !matches!(
                    row.kind,
                    BusyKind::Method | BusyKind::Pass | BusyKind::Spawn
                )
            })
            .cloned()
            .collect()
    }

    #[test]
    fn bt9027a_thread_info_becomes_a_named_reading_in_ms() {
        let mut name = [0 as std::os::raw::c_char; 64];
        for (slot, byte) in name.iter_mut().zip(b"notify-rs fsevents loop") {
            *slot = *byte as std::os::raw::c_char;
        }
        let reading = thread_info_reading(&name, 3_000_000, 1_500_000);
        assert_eq!(reading.name, "notify-rs fsevents loop");
        assert_eq!(reading.cpu_ms, 4.5);
    }

    #[test]
    fn bt9027a_watcher_and_blocking_threads_fill_their_rows() {
        let reading = |name: &str, cpu_ms| ThreadReading {
            name: name.into(),
            cpu_ms,
        };
        let threads = [
            reading("tokio-runtime-worker", 40.0),
            reading("notify-rs fsevents loop", 5.0),
            reading("tokio-runtime-blocking", 7.0),
        ];
        let rows = thread_rows(&threads, 0.0, 60.0);
        let of = |kind| rows.iter().find(|r| r.kind == kind).unwrap().cpu_ms;
        assert_eq!(of(BusyKind::Watcher), 5.0);
        assert_eq!(of(BusyKind::Blocking), 7.0);
        assert_eq!(of(BusyKind::Runtime), 48.0);
    }

    #[test]
    fn a_dropped_timer_adds_one_call_and_some_time() {
        for _ in 0..3 {
            drop(pass("busy_unit_pass"));
        }
        let row = snapshot()
            .into_iter()
            .find(|row| row.name == "busy_unit_pass")
            .unwrap();
        assert_eq!((row.calls, row.kind), (3, BusyKind::Pass));
        assert!(row.wall_ms > 0.0);
    }
}
