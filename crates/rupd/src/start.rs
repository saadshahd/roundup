use std::io::{self, Write};
use std::os::fd::AsFd;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use tokio::io::AsyncWriteExt;
use tokio::net::unix::pipe::Sender;
use tokio::net::{UnixListener, UnixStream};

const SHUTDOWN_BOUND: Duration = Duration::from_secs(6);
const LOCK_WAIT: Duration = Duration::from_secs(9);

pub fn start() -> io::Result<()> {
    let begun = std::time::Instant::now();
    #[cfg(target_os = "macos")]
    if let Err(err) = native::allow_raised_threads() {
        let _ = writeln!(
            io::stderr(),
            "rupd: threads stay at default priority: {err}"
        );
    }
    let workers = std::thread::available_parallelism().map_or(1, usize::from);
    let started = std::sync::atomic::AtomicUsize::new(0);
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(workers)
        .max_blocking_threads(agents::lane::BLOCKING_THREADS)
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

#[expect(clippy::disallowed_methods, reason = "LN11662 exception")]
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
    let data = crate::data::data_dir()?;
    let path = rpc::socket_path()?;
    let _project_lock = match crate::data::lock_project(&data, &project, &path, LOCK_WAIT) {
        Ok(lock) => lock,
        Err(err) => {
            let _ = writeln!(io::stderr(), "rupd: refusing to start: {err}");
            std::process::exit(1)
        }
    };
    let mut former = crate::data::lock_holder(&data, &project)
        .map(|holder| holder.former)
        .unwrap_or_default();
    crate::daemon_log::init(&data)?;
    agents::file_stream::open(data.join("file-event-id"));
    let observers = crate::Observers::from_env();
    let opened = crate::Daemon::open_observed(&project, &data, observers);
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

    let sidecar = std::env::current_exe()
        .ok()
        .and_then(|exe| crate::share::tailcat::Binary::beside(&exe));
    match sidecar {
        Some(binary) => {
            if let Err(err) = crate::share::tailcat::check(&binary) {
                let _ = writeln!(io::stderr(), "rupd: refusing to start: {err}");
                std::process::exit(1)
            }
            let tailcat = Arc::new(crate::share::tailcat::Tailcat::new(
                Arc::new(binary),
                Arc::new(provenance::now_ms),
            ));
            let share = Arc::new(
                crate::share::Share::new(
                    String::new(),
                    Arc::new(provenance::now_ms),
                    Arc::new(crate::share::Gh),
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

    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    if path.exists() && UnixStream::connect(&path).await.is_err() {
        std::fs::remove_file(&path)?;
    }
    let listener = UnixListener::bind(&path)?;
    let _ = writeln!(
        io::stderr(),
        "rupd: runtime_ms {runtime_ms:.6}\nrupd: serving {} on {} (open {:.2} ms, bound {:.2} ms)",
        project.display(),
        path.display(),
        opened_at.as_secs_f64() * 1e3,
        begun.elapsed().as_secs_f64() * 1e3
    );
    let secret = if notify_bound {
        let mut bytes = [0u8; 32];
        getrandom::fill(&mut bytes).map_err(|err| io::Error::other(err.to_string()))?;
        let secret = hex::encode(bytes);
        daemon.set_attest_secret(&secret);
        Some(secret)
    } else {
        None
    };
    let watchdog = crate::watchdog::Watchdog::start(
        daemon.agents.locks(),
        daemon
            .observers
            .hang_bound
            .unwrap_or(crate::watchdog::BOUND),
    )?;
    if let Some(gate) = daemon.observers.rail_gate.clone() {
        crate::observers::hold_rail_at_gate(gate, Arc::clone(&daemon.agents));
    }
    let daemon = Arc::new(daemon);
    daemon.start_idle_end();
    daemon.start_limits();
    daemon.start_pad_expiry();
    daemon.start_pad_answer_clear();
    daemon.start_resource_pushes();
    let root = rpc::spool::root()?;
    let retained = daemon.reattach_owners().await.map_err(io::Error::other)?;
    daemon.start_memory_guard(&retained)?;
    daemon.start_mac_load(&retained)?;
    let running = watchers.start(&daemon).await;
    if let Err(err) = daemon.start_phone().await {
        let _ = writeln!(io::stderr(), "rupd: phone access did not start: {err}");
    }
    former.retain(|former| !retained.contains(former));
    for old in retained {
        if old == path {
            continue;
        }
        crate::drain::serve_old_path(&daemon, &root, old).await;
    }
    daemon.keep_spares();
    daemon.end_snoozes();
    daemon.save_drafts();
    daemon.delete_leftover_worktrees();
    daemon.resume_removals();
    tokio::spawn(crate::drain::run_after(root, path.clone(), former));
    if !attached {
        return crate::connection::serve_watched(listener, daemon, running).await;
    }
    let mut by = contracts::agent::EndedBy::AppQuit;
    let ended = async {
        if notify_bound {
            let mut stdout = Sender::from_owned_fd(io::stdout().as_fd().try_clone_to_owned()?)?;
            let line = format!("rupd-bound {}\n", secret.unwrap_or_default());
            tokio::time::timeout(Duration::from_secs(1), stdout.write_all(line.as_bytes()))
                .await
                .map_err(|_| {
                    io::Error::new(io::ErrorKind::TimedOut, "startup notification timed out")
                })??;
        }
        let stdin_closed = tokio::task::spawn_blocking(move || {
            let closed = io::copy(&mut io::stdin().lock(), &mut io::sink());
            watchdog.stdin_closed();
            closed
        });
        tokio::select! {
            served = crate::connection::serve_watched(listener, Arc::clone(&daemon), running) => {
                by = contracts::agent::EndedBy::DaemonRestart;
                served
            }
            closed = stdin_closed => closed.map_err(io::Error::other)?.map(drop),
        }
    }
    .await;
    let _ = writeln!(io::stderr(), "rupd: stopping");
    let stopped = daemon.stop_terminals_by(by).await.map_err(io::Error::other);
    ended.and(stopped)
}

async fn ci(args: &[std::ffi::OsString]) -> io::Result<()> {
    let after = |flag: &str| {
        args.iter()
            .position(|arg| arg == flag)
            .and_then(|at| args.get(at + 1))
    };
    if let Some(run_id) = after("--after").and_then(|id| id.to_str()) {
        let here = std::env::current_dir()?;
        match crate::ci::after("gh".as_ref(), &here, run_id).await {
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
    if let Err(err) = crate::ci::run(key, &out).await {
        let _ = writeln!(io::stderr(), "rupd --ci: {err}");
        std::process::exit(1)
    }
    Ok(())
}
