use std::io::{self, Write};
use std::os::fd::AsFd;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use tokio::io::AsyncWriteExt;
use tokio::net::unix::pipe::Sender;
use tokio::net::{UnixListener, UnixStream};

const SHUTDOWN_BOUND: Duration = Duration::from_secs(6);
const LOCK_WAIT: Duration = Duration::from_secs(3);

fn main() -> io::Result<()> {
    let begun = std::time::Instant::now();
    // Keep tokio::main's default runtime; its creation precedes the async open timer.
    // ES8859b: its threads carry every keystroke and echo, so they run ahead of default work.
    // FC8936a: tokio names its workers and its blocking pool alike, and starts every worker first, so the name says which a thread is.
    let workers = std::thread::available_parallelism().map_or(1, usize::from);
    let started = std::sync::atomic::AtomicUsize::new(0);
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(workers)
        .thread_name_fn(move || {
            let n = started.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            if n < workers {
                format!("rupd-worker-{n}")
            } else {
                format!("rupd-blocking-{}", n - workers)
            }
        })
        .enable_all()
        .on_thread_start(terminal::prefer_current_thread)
        .build()?;
    let runtime_ms = begun.elapsed().as_secs_f64() * 1e3;
    let outcome = runtime.block_on(run(runtime_ms));
    runtime.shutdown_timeout(SHUTDOWN_BOUND);
    outcome
}

async fn run(runtime_ms: f64) -> io::Result<()> {
    let begun = std::time::Instant::now();
    let mut args: Vec<_> = std::env::args_os().skip(1).collect();
    if args.iter().any(|arg| arg == "--ci") {
        return ci(&args).await;
    }
    let attached = args.iter().any(|arg| arg == "--attached");
    let notify_bound = args.iter().any(|arg| arg == "--notify-bound");
    args.retain(|arg| arg != "--attached" && arg != "--notify-bound");
    if notify_bound && !attached {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "--notify-bound requires --attached",
        ));
    }
    let project = args
        .first()
        .map_or_else(std::env::current_dir, |dir| Ok(PathBuf::from(dir)))?;
    // N1: the Project's data lives in the App's data dir, never in the Project dir.
    let data = rupd::data::data_dir()?;
    let _project_lock = match rupd::data::lock_project(&data, &project, LOCK_WAIT) {
        Ok(lock) => lock,
        Err(err) => {
            let _ = writeln!(io::stderr(), "rupd: refusing to start: {err}");
            std::process::exit(1)
        }
    };
    rupd::daemon_log::init(&data)?;
    agents::file_stream::open(data.join("file-event-id"));
    let observers = rupd::Observers::from_env();
    let opened = rupd::Daemon::open_observed(&project, &data, observers);
    let opened_at = begun.elapsed();
    let (daemon, watchers) = match opened {
        Ok(opened) => opened,
        Err(err) => {
            let _ = writeln!(io::stderr(), "rupd: refusing to start: {err}");
            std::process::exit(1)
        }
    };

    tokio::spawn(async {
        let mut every = tokio::time::interval(std::time::Duration::from_secs(5));
        loop {
            every.tick().await;
            drop(
                tokio::task::spawn_blocking(|| {
                    if let Ok(registry) = rpc::helper::Registry::shared() {
                        registry.sweep(|line| {
                            let _ = writeln!(io::stderr(), "rupd: {line}");
                        });
                    }
                })
                .await,
            );
        }
    });

    // A build without the sidecar (a dev run) shares nothing; a sidecar of another version stops rupd.
    let sidecar = std::env::current_exe()
        .ok()
        .and_then(|exe| rupd::share::tailcat::Binary::beside(&exe));
    match sidecar {
        Some(binary) => {
            if let Err(err) = rupd::share::tailcat::check(&binary) {
                let _ = writeln!(io::stderr(), "rupd: refusing to start: {err}");
                std::process::exit(1)
            }
            let tailcat = Arc::new(rupd::share::tailcat::Tailcat::new(
                Arc::new(binary),
                Arc::new(provenance::now_ms),
            ));
            let share = Arc::new(
                rupd::share::Share::new(
                    String::new(),
                    Arc::new(provenance::now_ms),
                    Arc::new(rupd::share::Gh),
                )
                .with_store(data.join("share-links.json"))
                .with_tailcat(Arc::clone(&tailcat)),
            );
            daemon.set_share(Arc::clone(&share));
            drop(tokio::task::spawn_blocking(move || {
                for (workstream, cause) in share.resume() {
                    let _ = writeln!(
                        io::stderr(),
                        "rupd: share of {workstream} did not resume: {cause}"
                    );
                }
            }));
            tokio::spawn(async move {
                let mut every = tokio::time::interval(Duration::from_secs(1));
                loop {
                    every.tick().await;
                    let tailcat = Arc::clone(&tailcat);
                    drop(tokio::task::spawn_blocking(move || tailcat.supervise()).await);
                }
            });
        }
        None => {
            let _ = writeln!(io::stderr(), "rupd: no tailcat beside rupd, sharing is off");
        }
    }

    let path = rpc::socket_path()?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    // A stale socket from a crashed run would make bind fail; a live one is caught by connect.
    if path.exists() && UnixStream::connect(&path).await.is_err() {
        std::fs::remove_file(&path)?;
    }
    let listener = UnixListener::bind(&path)?;
    // Keep open/bound relative to async entry so existing startup logs stay comparable.
    let _ = writeln!(
        io::stderr(),
        "rupd: runtime_ms {runtime_ms:.6}\nrupd: serving {} on {} (open {:.2} ms, bound {:.2} ms)",
        project.display(),
        path.display(),
        opened_at.as_secs_f64() * 1e3,
        begun.elapsed().as_secs_f64() * 1e3
    );
    // EP1: a fresh secret per start, kept in memory and written only to the App's stdout.
    let secret = if notify_bound {
        let mut bytes = [0u8; 32];
        getrandom::fill(&mut bytes).map_err(|err| io::Error::other(err.to_string()))?;
        let secret = hex::encode(bytes);
        daemon.set_attest_secret(&secret);
        Some(secret)
    } else {
        None
    };
    let daemon = Arc::new(daemon);
    daemon.start_idle_end();
    daemon.start_limits();
    daemon.start_pad_expiry();
    daemon.start_pad_answer_clear();
    daemon.start_resource_pushes();
    if let Err(err) = daemon.start_phone().await {
        let _ = writeln!(io::stderr(), "rupd: phone access did not start: {err}");
    }
    let root = rpc::spool::root()?;
    // A12a, S1: retained programs still call the socket of the run that started them, and their
    // hooks still queue under it (SP8684c).
    let retained = daemon.reattach_owners().await.map_err(io::Error::other)?;
    daemon.start_memory_guard(&retained)?;
    daemon.start_mac_load(&retained)?;
    for old in retained {
        if old == path {
            continue;
        }
        rupd::drain::serve_old_path(&daemon, &root, old).await;
    }
    daemon.keep_spares();
    daemon.save_drafts();
    daemon.delete_leftover_worktrees();
    // A8473b: hooks only write the Spool; this applies it, in order, once.
    tokio::spawn(rupd::drain::run(root, path.clone()));
    if !attached {
        return rupd::serve(listener, daemon, watchers).await;
    }
    let mut by = contracts::agent::EndedBy::AppQuit;
    let ended = async {
        if notify_bound {
            // STARTUP.md: a bounded nonblocking write, never a log or proof of readiness.
            // Do this before starting the blocking stdin reader so failure can exit while
            // the parent still holds stdin open, and still reaches Terminal cleanup below.
            let mut stdout = Sender::from_owned_fd(io::stdout().as_fd().try_clone_to_owned()?)?;
            let line = format!("rupd-bound {}\n", secret.unwrap_or_default());
            tokio::time::timeout(Duration::from_secs(1), stdout.write_all(line.as_bytes()))
                .await
                .map_err(|_| {
                    io::Error::new(io::ErrorKind::TimedOut, "startup notification timed out")
                })??;
        }
        // The App holds our stdin open; its exit, even a crash, closes it. Its bytes are drained
        // and discarded; only end of file matters.
        let stdin_closed =
            tokio::task::spawn_blocking(|| io::copy(&mut io::stdin().lock(), &mut io::sink()));
        tokio::select! {
            served = rupd::serve(listener, Arc::clone(&daemon), watchers) => {
                by = contracts::agent::EndedBy::DaemonRestart;
                served
            }
            closed = stdin_closed => closed.map_err(io::Error::other)?.map(drop),
        }
    }
    .await;
    // An App that crashed has closed stderr too; a failed log write must not skip the stop.
    let _ = writeln!(io::stderr(), "rupd: stopping");
    let stopped = daemon.stop_terminals_by(by).await.map_err(io::Error::other);
    ended.and(stopped)
}

/// HU11a: `rupd --ci --run <run key> [--out <dir>]`, with no App and no Mac socket.
async fn ci(args: &[std::ffi::OsString]) -> io::Result<()> {
    let after = |flag: &str| {
        args.iter()
            .position(|arg| arg == flag)
            .and_then(|at| args.get(at + 1))
    };
    if let Some(run_id) = after("--after").and_then(|id| id.to_str()) {
        let here = std::env::current_dir()?;
        match rupd::ci::after("gh".as_ref(), &here, run_id).await {
            Ok(done) => {
                let _ = writeln!(io::stderr(), "rupd --ci: after {run_id}: {done:?}");
                return Ok(());
            }
            Err(err) => {
                let _ = writeln!(io::stderr(), "rupd --ci: {err}");
                std::process::exit(1)
            }
        }
    }
    let Some(key) = after("--run").and_then(|key| key.to_str()) else {
        let _ = writeln!(
            io::stderr(),
            "rupd --ci: needs --run <run key> or --after <run id>"
        );
        std::process::exit(2)
    };
    let out = after("--out").map_or_else(
        || std::env::temp_dir().join(format!("roundup-ci-{key}")),
        PathBuf::from,
    );
    if let Err(err) = rupd::ci::run(key, &out).await {
        let _ = writeln!(io::stderr(), "rupd --ci: {err}");
        std::process::exit(1)
    }
    Ok(())
}
