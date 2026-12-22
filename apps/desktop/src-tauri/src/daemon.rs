//! App access to Daemon launches and global naming preferences.

use crate::Unpoisoned;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::process::{ExitStatus, Stdio};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use rpc::{Client, RpcError};
pub(crate) use rupd::data::naming_settings;
use serde_json::Value;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};
use tokio::process::{Child, ChildStderr, ChildStdin, ChildStdout, Command};
use tokio::time::timeout;

use crate::config::Config;

const STDERR_LINES_KEPT: usize = 20;
/// A grandchild that inherited the Daemon's stderr can hold the pipe open after the Daemon is gone.
const STDERR_DRAIN_BOUND: Duration = Duration::from_secs(1);

pub struct Started {
    pub client: Client,
    /// Kept open and never written: its closing is how the Daemon learns the App is gone (D1).
    pub stdin: ChildStdin,
    pub child: Child,
    pub socket: OwnedSocket,
    pub secret: Secret,
}

/// EP1: what rupd wrote at start. Only this App holds it, in memory; it is never logged or
/// passed on, so `Debug` is not derived.
#[derive(Clone)]
pub struct Secret(Arc<str>);

/// `rupd-bound `, 64 hex digits of the secret and a newline.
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

    /// A connection to `socket` whose first call is `app.attest`, so it holds the Daemon's trust in
    /// this App.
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

/// The socket file this App's Daemon creates; removed when the App is done with the Daemon, so a
/// crashed Daemon's leftover path never makes the next run's bind fail.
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

/// The `rupd <project> --attached` launch on `socket`. CH7077b: an installed build's Daemon gets
/// none of a checkout's variables, so it runs the `rup` and sidecar of its own bundle; CH7077c:
/// Dev's keeps its Terminals in its own herdr-core session.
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

/// Starts `rupd <project> --attached` on `socket` and returns once it answers `daemon.ping`.
/// `data_dir` is the App's data folder, where the Daemon keeps the Project's data (N1).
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

    let failure = tokio::select! {
        status = child.wait() => match status {
            Ok(status) => format!("exited before it answered ({})", describe(status)),
            Err(err) => format!("could not be waited on: {err}"),
        },
        ready = timeout(config.ready_bound, connect_after_bound(stdout, socket)) => match ready {
            Ok(Ok((client, secret))) => return Ok(Started { client, stdin, child, socket: owned_socket, secret }),
            Ok(Err(failure)) => failure,
            Err(_) => format!("did not answer daemon.ping within {:?}", config.ready_bound),
        },
    };
    if let Err(err) = child.kill().await {
        log::warn!(target: "roundup::shell", "stop refused Daemon: IO {:?}", err.kind());
    }
    // The drain ends when the pipe closes; if it does not, the tail is as complete as it will get.
    let _ = timeout(STDERR_DRAIN_BOUND, drain).await;
    Err(RpcError::internal(failure_text(&failure, &tail.text())))
}

/// The error's first line is all the App shows, so it leads with the Daemon's last stderr line
/// (its cause) and then the failure; the whole tail follows on the lines after it (S6123a).
fn failure_text(failure: &str, tail: &str) -> String {
    match tail.lines().rev().find(|line| !line.trim().is_empty()) {
        Some(last) => format!("{}; rupd {failure}\n{tail}", last.trim()),
        None => format!("rupd {failure}"),
    }
}

pub struct End {
    pub within: Duration,
    pub gone: tokio::sync::oneshot::Sender<()>,
}

/// Calls `on_exit` with the Daemon's exit code, `None` when a signal ended it.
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

/// STARTUP.md's notification permits a connection attempt; only ping proves readiness.
async fn connect_after_bound(
    mut stdout: ChildStdout,
    socket: &Path,
) -> Result<(Client, Secret), String> {
    let mut signal = [0; BOUND_LINE];
    stdout
        .read_exact(&mut signal)
        .await
        .map_err(|err| format!("could not read bound notification: {err}"))?;
    let secret = Secret::parse(&signal)?;
    drop(stdout);
    let client = Client::connect(socket)
        .await
        .map_err(|err| format!("could not connect after bound notification: {err}"))?;
    let client = secret
        .attest(client)
        .await
        .map_err(|err| format!("could not connect after bound notification: {err}"))?;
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
        super::connect_after_bound(stdout, &socket).await.unwrap();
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

    // Keep attempted launches at the audited Daemon owner, using only the caller's temp folder.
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
