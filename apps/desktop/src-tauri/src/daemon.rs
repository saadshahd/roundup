use crate::Unpoisoned;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::process::{ExitStatus, Stdio};
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use rpc::{Client, RpcError};
pub(crate) use rupd::data::global_settings;
use serde_json::Value;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};
use tokio::process::{Child, ChildStderr, ChildStdin, ChildStdout, Command};
use tokio::time::timeout;

use crate::config::Config;

const STDERR_LINES_KEPT: usize = 20;
const STDERR_DRAIN_BOUND: Duration = Duration::from_secs(1);

pub struct Started {
    pub client: Client,
    pub stdin: ChildStdin,
    pub child: Child,
    pub socket: OwnedSocket,
    pub secret: Secret,
}

#[derive(Clone)]
pub struct Secret(Arc<str>);

const BOUND_LINE: usize = 11 + 64 + 1;

impl Secret {
    fn parse(line: &[u8]) -> Result<Self, String> {
        let secret = line
            .strip_prefix(b"rupd-bound ")
            .and_then(|rest| rest.strip_suffix(b"\n"))
            .filter(|hex| hex.len() == 64 && hex.iter().all(u8::is_ascii_hexdigit))
            .ok_or("sent an invalid bound notification")?;
        Ok(Self(String::from_utf8_lossy(secret).into()))
    }

    pub async fn connect(
        &self,
        socket: &Path,
        project: &str,
        operation: &str,
    ) -> Result<Client, RpcError> {
        let client = Client::connect(socket).await.map_err(|err| {
            RpcError::internal(format!(
                "{project}: could not {operation}; its Daemon is not running ({err})"
            ))
        })?;
        self.attest(client).await
    }

    async fn attest(&self, client: Client) -> Result<Client, RpcError> {
        client
            .request("app.attest", serde_json::json!({ "secret": &*self.0 }))
            .await?;
        Ok(client)
    }
}

pub struct OwnedSocket(PathBuf);

impl OwnedSocket {
    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for OwnedSocket {
    fn drop(&mut self) {
        match std::fs::remove_file(&self.0) {
            Ok(()) => {}
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
            Err(err) => {
                log::warn!(target: "roundup::shell", "remove Daemon socket: IO {:?}", err.kind())
            }
        }
    }
}

#[derive(Clone, Default)]
struct StderrTail(Arc<Mutex<VecDeque<String>>>);

impl StderrTail {
    fn push(&self, line: String) {
        let mut lines = self.0.lock().unpoisoned();
        if lines.len() == STDERR_LINES_KEPT {
            lines.pop_front();
        }
        lines.push_back(line);
    }

    fn text(&self) -> String {
        let lines = self.0.lock().unpoisoned();
        lines.iter().cloned().collect::<Vec<_>>().join("\n")
    }
}

fn command(config: &Config, project: &Path, socket: &Path, data_dir: Option<&Path>) -> Command {
    let mut command = Command::new(&config.rupd_bin);
    command
        .arg(project)
        .arg("--attached")
        .arg("--notify-bound")
        .env("RUPD_SOCKET", socket);
    if let Some(dir) = data_dir {
        command.env("ROUNDUP_DATA_DIR", dir);
    }
    if config.channel.installed() {
        for name in crate::channel::CHECKOUT_VARS {
            command.env_remove(name);
        }
    }
    if let Some(session) = config.channel.core_session() {
        command.env("RUPD_CORE_SESSION", session);
    }
    command
}

const STEP_CONNECT: u8 = 1;
const STEP_ATTEST: u8 = 2;
const STEP_PING: u8 = 3;

pub async fn start(
    config: &Config,
    project: &Path,
    socket: &Path,
    data_dir: Option<&Path>,
) -> Result<Started, RpcError> {
    let mut child = command(config, project, socket, data_dir)
        .kill_on_drop(true)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|err| {
            log::warn!(target: "roundup::shell", "start Project Daemon: IO {:?}", err.kind());
            RpcError::internal(format!("cannot start {}: {err}", config.rupd_bin.display()))
        })?;
    let (Some(stdin), Some(stdout), Some(stderr)) =
        (child.stdin.take(), child.stdout.take(), child.stderr.take())
    else {
        return Err(RpcError::internal("the Project Daemon's pipes are missing"));
    };
    let owned_socket = OwnedSocket(socket.to_path_buf());
    let tail = StderrTail::default();
    let drain = tauri::async_runtime::spawn(drain(stderr, tail.clone()));

    let step = Arc::new(AtomicU8::new(0));
    let failure = tokio::select! {
        status = child.wait() => match status {
            Ok(status) => format!("exited before it answered ({})", describe(status)),
            Err(err) => format!("could not be waited on: {err}"),
        },
        ready = timeout(config.ready_bound, connect_after_bound(stdout, socket, &step)) => match ready {
            Ok(Ok((client, secret))) => return Ok(Started { client, stdin, child, socket: owned_socket, secret }),
            Ok(Err(failure)) => failure,
            Err(_) => stalled(step.load(Ordering::Relaxed), config.ready_bound),
        },
    };
    if let Err(err) = child.kill().await {
        log::warn!(target: "roundup::shell", "stop refused Daemon: IO {:?}", err.kind());
    }
    let _ = timeout(STDERR_DRAIN_BOUND, drain).await;
    Err(RpcError::internal(failure_text(&failure, &tail.text())))
}

fn stalled(step: u8, bound: Duration) -> String {
    let name = match step {
        STEP_CONNECT => "connect",
        STEP_ATTEST => "attest",
        STEP_PING => "daemon.ping",
        _ => return format!("did not answer daemon.ping within {bound:?}"),
    };
    format!("did not answer daemon.ping within {bound:?} (stalled at {name})")
}

fn routine(line: &str) -> bool {
    let line = line.trim();
    line.starts_with("info:")
        || line.starts_with("rupd: info:")
        || line.starts_with("rupd: serving ")
}

fn failure_text(failure: &str, tail: &str) -> String {
    if tail.trim().is_empty() {
        return format!("rupd {failure}");
    }
    match tail
        .lines()
        .rev()
        .find(|line| !line.trim().is_empty() && !routine(line))
    {
        Some(last) => format!("{}; rupd {failure}\n{tail}", last.trim()),
        None => format!("rupd {failure}\n{tail}"),
    }
}

pub struct End {
    pub within: Duration,
    pub gone: tokio::sync::oneshot::Sender<()>,
}

pub fn watch_exit(
    mut child: Child,
    on_exit: impl FnOnce(Option<i32>) + Send + 'static,
) -> tokio::sync::oneshot::Sender<End> {
    let (end, ending) = tokio::sync::oneshot::channel::<End>();
    tauri::async_runtime::spawn(async move {
        let (waited, gone) = tokio::select! {
            waited = child.wait() => (waited, None),
            Ok(End { within, gone }) = ending => (ended_within(&mut child, within).await, Some(gone)),
        };
        if let Some(gone) = gone {
            let _ = gone.send(());
        }
        match waited {
            Ok(status) => on_exit(status.code()),
            Err(err) => {
                log::warn!(target: "roundup::shell", "wait for Daemon exit: IO {:?}", err.kind());
                on_exit(None);
            }
        }
    });
    end
}

async fn ended_within(child: &mut Child, bound: Duration) -> std::io::Result<ExitStatus> {
    if let Ok(waited) = timeout(bound, child.wait()).await {
        return waited;
    }
    if let Err(err) = child.start_kill() {
        log::warn!(target: "roundup::shell", "kill Daemon: IO {:?}", err.kind());
    }
    child.wait().await
}

pub async fn answers(socket: &Path) -> bool {
    match Client::connect(socket).await {
        Ok(client) => client.request("daemon.ping", Value::Null).await.is_ok(),
        Err(_) => false,
    }
}

fn describe(status: ExitStatus) -> String {
    status.code().map_or_else(
        || "ended by a signal".to_owned(),
        |code| format!("exit code {code}"),
    )
}

async fn connect_after_bound(
    mut stdout: ChildStdout,
    socket: &Path,
    step: &AtomicU8,
) -> Result<(Client, Secret), String> {
    let mut signal = [0; BOUND_LINE];
    stdout
        .read_exact(&mut signal)
        .await
        .map_err(|err| format!("could not read bound notification: {err}"))?;
    let secret = Secret::parse(&signal)?;
    drop(stdout);
    step.store(STEP_CONNECT, Ordering::Relaxed);
    let client = Client::connect(socket)
        .await
        .map_err(|err| format!("could not connect after bound notification: {err}"))?;
    step.store(STEP_ATTEST, Ordering::Relaxed);
    let client = secret
        .attest(client)
        .await
        .map_err(|err| format!("could not connect after bound notification: {err}"))?;
    step.store(STEP_PING, Ordering::Relaxed);
    client
        .request("daemon.ping", Value::Null)
        .await
        .map_err(|err| format!("did not answer daemon.ping after bound notification: {err}"))?;
    Ok((client, secret))
}

async fn drain(stderr: ChildStderr, tail: StderrTail) {
    let mut reader = BufReader::new(stderr);
    let mut bytes = Vec::new();
    loop {
        bytes.clear();
        match reader.read_until(b'\n', &mut bytes).await {
            Ok(0) => return,
            Ok(_) => {
                let line = String::from_utf8_lossy(&bytes).trim_end().to_owned();
                tail.push(line);
            }
            Err(err) => {
                log::warn!(target: "roundup::shell", "read Daemon stderr: IO {:?}", err.kind());
                return;
            }
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::path::Path;
    use std::sync::atomic::AtomicU8;

    #[tokio::test]
    async fn ep1_the_client_attests_first_after_parsing_the_bound_line() {
        use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
        let secret = "ab".repeat(32);
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("rupd.sock");
        let listener = tokio::net::UnixListener::bind(&socket).unwrap();
        let fake = tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            let (read, mut write) = stream.into_split();
            let mut lines = BufReader::new(read).lines();
            let mut seen = Vec::new();
            while let Some(line) = lines.next_line().await.unwrap() {
                let request: serde_json::Value = serde_json::from_str(&line).unwrap();
                let answer = serde_json::json!({"jsonrpc":"2.0","id":request["id"],"result":null});
                write
                    .write_all(format!("{answer}\n").as_bytes())
                    .await
                    .unwrap();
                seen.push(request);
                if seen.len() == 2 {
                    break;
                }
            }
            seen
        });
        let mut child = tokio::process::Command::new("sh")
            .args(["-c", &format!("printf 'rupd-bound {secret}\\n'")])
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let stdout = child.stdout.take().unwrap();
        super::connect_after_bound(stdout, &socket, &AtomicU8::new(0))
            .await
            .unwrap();
        let seen = fake.await.unwrap();
        assert_eq!(seen[0]["method"], "app.attest");
        assert_eq!(seen[0]["params"], serde_json::json!({ "secret": secret }));
        assert_eq!(seen[1]["method"], "daemon.ping");
    }

    #[test]
    fn ep1_a_bound_line_without_a_secret_is_refused() {
        for line in [
            "rupd-bound\n".to_owned(),
            format!("rupd-bound {}\n", "z".repeat(64)),
            format!("rupd-bound {}", "a".repeat(64)),
        ] {
            assert!(super::Secret::parse(line.as_bytes()).is_err(), "{line:?}");
        }
    }

    #[test]
    fn s6123a_first_line_leads_with_the_last_stderr_line() {
        let failure = "exited before it answered (exit code 1)";
        let refusal = "rupd: refusing to start: x: Local data is incompatible with this build.";
        let tail = format!("warming up\n{refusal}");
        let text = super::failure_text(failure, &tail);
        let first = text.lines().next().unwrap();
        assert!(
            first.contains(refusal) && first.contains("exit code 1"),
            "{first}"
        );
        assert!(text.contains(&tail));

        let empty = super::failure_text(failure, "");
        assert!(empty.contains("exit code 1") && !empty.contains("stderr lines"));
        assert_eq!(empty.lines().count(), 1);
    }

    #[test]
    fn ch7077b_an_installed_builds_daemon_gets_its_bundles_files_and_dev_its_own_session() {
        use crate::Channel;
        let launch = |channel: Channel| {
            let mut config =
                crate::Config::locate(None, Path::new("/App/roundup"), Path::new("/tmp"), 1)
                    .unwrap();
            config.channel = channel;
            let command = super::command(&config, Path::new("/p"), Path::new("/s"), None);
            let envs: Vec<(String, Option<String>)> = command
                .as_std()
                .get_envs()
                .map(|(name, value)| {
                    let text = |s: &std::ffi::OsStr| s.to_string_lossy().into_owned();
                    (text(name), value.map(text))
                })
                .collect();
            envs
        };
        let removed =
            |envs: &[(String, Option<String>)], name: &str| envs.contains(&(name.to_owned(), None));
        let session = |envs: &[(String, Option<String>)]| {
            envs.iter()
                .find(|(name, _)| name == "RUPD_CORE_SESSION")
                .and_then(|(_, value)| value.clone())
        };
        for channel in [Channel::Stable, Channel::Dev] {
            let envs = launch(channel);
            for name in crate::channel::CHECKOUT_VARS {
                assert!(removed(&envs, name), "{channel:?} {name}");
            }
        }
        let source = launch(Channel::Source);
        assert!(!removed(&source, "ROUNDUP_RUP_BIN"));
        assert_eq!(
            session(&launch(Channel::Dev)).as_deref(),
            Some("roundup-dev")
        );
        assert_eq!(session(&launch(Channel::Stable)), None);
        assert_eq!(session(&source), None);
    }

    #[allow(
        clippy::disallowed_methods,
        reason = "a test thread is not the main thread"
    )]
    pub(crate) fn refuse_missing_executable(
        app: &tauri::AppHandle<tauri::test::MockRuntime>,
        dir: &Path,
        data: &Path,
    ) {
        let project = dir.join("project");
        std::fs::create_dir(&project).unwrap();
        let config = crate::Config::locate(
            Some(data.join("missing-rupd").into_os_string()),
            std::path::Path::new("/unused/roundup"),
            dir,
            std::process::id(),
        )
        .unwrap();
        let state = crate::AppState::new(config);
        assert!(tauri::async_runtime::block_on(state.open_project(app, &project)).is_err());
    }
}
