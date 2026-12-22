#![allow(dead_code)]

use std::cell::RefCell;
use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStderr, ChildStdin, Command, Stdio};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

#[path = "isolate.rs"]
pub mod isolate;
pub use isolate::isolate;

const START_BOUND: Duration = Duration::from_secs(15);

thread_local! {
    static LEFT_RUNNING: RefCell<HashMap<PathBuf, Arc<SharedHome>>> = RefCell::default();
}

struct SharedHome {
    folder: tempfile::TempDir,
    core: OnceLock<(isolate::ScratchHome, std::ffi::OsString)>,
}

impl SharedHome {
    fn of(project: &Path) -> Arc<Self> {
        LEFT_RUNNING
            .with_borrow_mut(|left| left.remove(project))
            .unwrap_or_else(|| {
                let run = std::env::vars_os()
                    .find_map(|(name, value)| {
                        (name == "NEXTEST_RUN_ID").then(|| value.to_string_lossy().into_owned())
                    })
                    .unwrap_or_default();
                Arc::new(Self {
                    folder: tempfile::Builder::new()
                        .prefix(&format!("rh{}", run.get(..8).unwrap_or_default()))
                        .tempdir_in("/tmp")
                        .unwrap(),
                    core: OnceLock::new(),
                })
            })
    }
}

impl Drop for SharedHome {
    fn drop(&mut self) {
        let Some((home, path)) = self.core.get() else {
            return;
        };
        let core = rupd::test_support::test_core();
        if let Err(err) = isolate::end_cores(home, core.as_deref(), path)
            && !std::thread::panicking()
        {
            panic!("{err}");
        }
    }
}

pub struct Rupd {
    pub child: Child,
    pub stdin: Option<ChildStdin>,
    pub stderr: Option<ChildStderr>,
    pub socket: PathBuf,
    home: Arc<SharedHome>,
    pub data: Option<tempfile::TempDir>,
    project: PathBuf,
    core_home: PathBuf,
    session: Option<String>,
    path: std::ffi::OsString,
}

pub fn start(
    rupd: &Path,
    project: &Path,
    attached: bool,
    configure: impl FnOnce(&mut Command),
) -> Rupd {
    let mut daemon = spawn(rupd, project, attached, configure);
    let started = Instant::now();
    loop {
        if ping(&daemon.socket) {
            return daemon;
        }
        let exited = daemon.child.try_wait().unwrap();
        if exited.is_some() || started.elapsed() > START_BOUND {
            let _ = daemon.child.kill();
            let _ = daemon.child.wait();
            let mut stderr = String::new();
            if let Some(mut pipe) = daemon.stderr.take() {
                let _ = pipe.read_to_string(&mut stderr);
            }
            panic!(
                "rupd did not answer daemon.ping within {START_BOUND:?} (exited: {exited:?}); stderr so far:\n{stderr}"
            );
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

pub fn spawn(
    rupd: &Path,
    project: &Path,
    attached: bool,
    configure: impl FnOnce(&mut Command),
) -> Rupd {
    let socket = project.join("rupd.sock");
    let mut command = Command::new(rupd);
    let home = SharedHome::of(project);
    isolate(
        &mut command,
        project,
        home.folder.path(),
        std::env::vars_os().map(|(name, _)| name),
    );
    command
        .arg(project)
        .env("RUPD_SOCKET", &socket)
        .env("RUPQ_DIR", project.join("rupq"))
        .stderr(Stdio::piped());
    if attached {
        command.arg("--attached").stdin(Stdio::piped());
    }
    configure(&mut command);
    let socket = command
        .get_envs()
        .find_map(|(key, value)| (key == "RUPD_SOCKET").then_some(value).flatten())
        .map(PathBuf::from)
        .expect("the harness sets RUPD_SOCKET");
    let core_home = command
        .get_envs()
        .find_map(|(key, value)| (key == "HOME").then_some(value).flatten())
        .map_or_else(|| home.folder.path().to_owned(), PathBuf::from);
    let session = command
        .get_envs()
        .find_map(|(key, value)| (key == "RUPD_CORE_SESSION").then_some(value).flatten())
        .map(|name| name.to_string_lossy().into_owned());
    let path = command
        .get_envs()
        .find_map(|(key, value)| (key == "PATH").then_some(value).flatten())
        .map(ToOwned::to_owned)
        .or_else(|| std::env::vars_os().find_map(|(name, value)| (name == "PATH").then_some(value)))
        .unwrap_or_default();
    let (first_home, _) = home
        .core
        .get_or_init(|| (isolate::ScratchHome::new(&core_home).unwrap(), path.clone()));
    assert_eq!(
        first_home.path(),
        core_home,
        "a restarted Daemon keeps the first one's HOME"
    );
    let supplied = command
        .get_envs()
        .find_map(|(key, value)| (key == "ROUNDUP_DATA_DIR").then_some(value).flatten());
    let data = if let Some(path) = supplied {
        assert!(
            Path::new(path).is_absolute(),
            "caller data must be absolute"
        );
        None
    } else {
        let data = tempfile::tempdir().unwrap();
        let path = data.path().canonicalize().unwrap();
        command.env("ROUNDUP_DATA_DIR", path);
        Some(data)
    };
    let mut child = command.spawn().unwrap();
    Rupd {
        stdin: child.stdin.take(),
        stderr: child.stderr.take(),
        child,
        socket,
        home,
        data,
        project: project.to_owned(),
        core_home,
        session,
        path,
    }
}

fn ping(socket: &Path) -> bool {
    std::thread::scope(|scope| {
        scope
            .spawn(|| {
                tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .unwrap()
                    .block_on(async {
                        let Ok(client) = rpc::Client::connect(socket).await else {
                            return false;
                        };
                        let reply = tokio::time::timeout(
                            Duration::from_secs(2),
                            client.request("daemon.ping", ()),
                        )
                        .await;
                        matches!(reply, Ok(Ok(pong)) if pong["pong"] == true)
                    })
            })
            .join()
            .unwrap()
    })
}

pub async fn spool_drained(project: &Path) {
    spool_drained_where(project, |_| true).await;
}

pub async fn agent_spool_drained(project: &Path, agent: &str) {
    spool_drained_where(project, |line| line == agent).await;
}

async fn spool_drained_where(project: &Path, wanted: impl Fn(&str) -> bool) {
    let queue = rpc::spool::queue(&project.join("rupq"), &project.join("rupd.sock"));
    let mut ticks = tokio::time::interval(Duration::from_millis(20));
    tokio::time::timeout(START_BOUND, async {
        loop {
            ticks.tick().await;
            if !rpc::spool::pending(&queue)
                .unwrap()
                .iter()
                .any(|entry| wanted(entry.agent()))
            {
                return;
            }
        }
    })
    .await
    .expect("the Daemon drained the Spool");
}

impl Drop for Rupd {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Rupd {
    pub fn leave_survivors(&mut self) {
        LEFT_RUNNING.with_borrow_mut(|left| left.insert(self.project.clone(), self.home.clone()));
    }

    pub fn home(&self) -> &Path {
        &self.core_home
    }

    pub fn core_command(&self, args: &[&str]) -> Option<Command> {
        let session = self.session.as_ref()?;
        Some(rupd::test_support::core_command(
            &self.core_home,
            session,
            &self.path,
            args,
        ))
    }
}
