#![allow(dead_code)]

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStderr, ChildStdin, Command, Stdio};
use std::time::{Duration, Instant};

const START_BOUND: Duration = Duration::from_secs(15);

pub struct Rupd {
    pub child: Child,
    pub stdin: Option<ChildStdin>,
    pub stderr: Option<ChildStderr>,
    pub socket: PathBuf,
    pub data: Option<tempfile::TempDir>,
    home: tempfile::TempDir,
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
    let home = tempfile::Builder::new()
        .prefix("rh")
        .tempdir_in("/tmp")
        .unwrap();
    isolate(
        &mut command,
        project,
        home.path(),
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
        .map_or_else(|| home.path().to_owned(), PathBuf::from);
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
        data,
        home,
        core_home,
        session,
        path,
    }
}

pub fn isolate(
    command: &mut Command,
    project: &Path,
    home: &Path,
    inherited: impl IntoIterator<Item = std::ffi::OsString>,
) {
    for name in inherited {
        let text = name.to_string_lossy();
        if ["HC_", "ROUNDUP_", "RUPD_"]
            .iter()
            .any(|prefix| text.starts_with(prefix))
        {
            command.env_remove(&name);
        }
    }
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    project.hash(&mut hasher);
    command.env("HOME", home);
    command.env(
        "RUPD_CORE_SESSION",
        format!("t{:08x}", hasher.finish() as u32),
    );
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
        self.end_core();
    }
}

impl Rupd {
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

    fn end_core(&self) {
        let core = |args: &[&str]| self.core_command(args)?.output().ok();
        let Some(status) = core(&["server", "status", "--json"]) else {
            return;
        };
        let pid = serde_json::from_slice::<serde_json::Value>(&status.stdout)
            .ok()
            .and_then(|status| status["pid"].as_u64());
        let _ = core(&["server", "stop"]);
        if let Some(pid) = pid {
            let _ = Command::new("kill")
                .args(["-KILL", &pid.to_string()])
                .status();
        }
    }
}
