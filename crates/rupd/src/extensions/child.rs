use parking_lot::Mutex;
use std::collections::HashMap;
use std::ffi::OsStr;
use std::os::unix::process::ExitStatusExt;
use std::path::Path;
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};

use contracts::decide::{Answer, Question};
use contracts::extension::{
    CallError, Capability, FromExtension, Panel, Refused, StopReason, ToExtension,
};
use serde_json::Value;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::ChildStdin;
use tokio::sync::{Notify, mpsc, oneshot};

pub(super) const RUNNER: &str = include_str!("runner.js");
pub(super) const GRACE: std::time::Duration = std::time::Duration::from_secs(5);
const LOG_CAP: u64 = 256 * 1024;
const LINE_CAP: usize = 1 << 20;
const EXIT_WAIT: std::time::Duration = std::time::Duration::from_millis(500);

pub(super) struct Ran {
    pub answer: Option<Value>,
    pub failure: Option<String>,
}

pub(super) type Registered = Result<Vec<Value>, String>;

pub(super) struct Call {
    pub id: u64,
    pub path: String,
    pub params: Value,
}

pub(super) enum Shown {
    Panel { ask: u32, panel: Panel },
    Health { note: String },
    Problem { cause: String },
}

pub(super) struct Failed {
    pub cause: String,
    pub fixable: bool,
}

impl Failed {
    fn unfixable(cause: impl Into<String>) -> Self {
        Self {
            cause: cause.into(),
            fixable: false,
        }
    }
}

struct Deciding {
    questions: Vec<Question>,
    reply: oneshot::Sender<Result<Vec<Answer>, Failed>>,
}

pub(super) struct Child {
    pub id: u64,
    stdin: tokio::sync::Mutex<Option<ChildStdin>>,
    pending: Mutex<HashMap<u64, oneshot::Sender<Ran>>>,
    deciding: Mutex<HashMap<String, Deciding>>,
    next: AtomicU64,
    stop: Notify,
    gone: tokio::sync::watch::Sender<Option<Exit>>,
}

#[derive(Clone, Copy)]
pub(super) enum Exit {
    Code(i32),
    Signal(i32),
    Unknown,
}

impl From<std::process::ExitStatus> for Exit {
    fn from(status: std::process::ExitStatus) -> Self {
        match (status.code(), status.signal()) {
            (Some(code), _) => Self::Code(code),
            (None, Some(signal)) => Self::Signal(signal),
            (None, None) => Self::Unknown,
        }
    }
}

impl std::fmt::Display for Exit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Code(code) => write!(f, "exited ({code})"),
            Self::Signal(signal) => write!(f, "was killed (signal {signal})"),
            Self::Unknown => write!(f, "ended"),
        }
    }
}

pub(super) struct Ended {
    pub in_flight: usize,
    pub exit: Exit,
}

pub(super) struct Started {
    pub child: std::sync::Arc<Child>,
    pub registered: oneshot::Receiver<Registered>,
    pub calls: Option<mpsc::UnboundedReceiver<Call>>,
    pub shown: mpsc::UnboundedReceiver<Shown>,
    pub ended: oneshot::Receiver<Ended>,
}

static IDS: AtomicU64 = AtomicU64::new(1);

impl Child {
    pub(super) fn start(
        node: &OsStr,
        folder: &Path,
        module: &Path,
        granted: Vec<Capability>,
        log: Option<&Path>,
    ) -> std::io::Result<Started> {
        let mut process = rpc::busy::async_command(node)
            .arg("--disable-sigusr1")
            .arg("-e")
            .arg(RUNNER)
            .arg(module)
            .current_dir(folder)
            .env_remove("NODE_OPTIONS")
            .env("NODE_USE_ENV_PROXY", "1")
            .env("NODE_USE_SYSTEM_CA", "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()?;
        let log = log.and_then(fresh_log);
        let mut last_line = log.as_ref().and_then(|file| file.try_clone().ok());
        if let Some(stderr) = process.stderr.take() {
            tokio::spawn(keep_log(stderr, log));
        }
        let stdin = process
            .stdin
            .take()
            .ok_or_else(|| std::io::Error::other("stdin was not piped"))?;
        let stdout = process
            .stdout
            .take()
            .ok_or_else(|| std::io::Error::other("stdout was not piped"))?;
        let child = std::sync::Arc::new(Self {
            id: IDS.fetch_add(1, Ordering::Relaxed),
            stdin: tokio::sync::Mutex::new(Some(stdin)),
            pending: Mutex::default(),
            deciding: Mutex::default(),
            next: AtomicU64::new(1),
            stop: Notify::new(),
            gone: tokio::sync::watch::channel(None).0,
        });
        let (registered_tx, registered) = oneshot::channel();
        let (calls_tx, calls) = mpsc::unbounded_channel();
        let (shown_tx, shown) = mpsc::unbounded_channel();
        let (ended_tx, ended) = oneshot::channel();
        let driven = std::sync::Arc::clone(&child);
        tokio::spawn(async move {
            let mut registered_tx = Some(registered_tx);
            let _ = driven
                .send(&ToExtension::Hello {
                    offers: vec![
                        Capability::Panel,
                        Capability::Service,
                        Capability::AgentsPlace,
                        Capability::AgentsSettings,
                        Capability::Asks,
                        Capability::TodosOwn,
                        Capability::Github,
                        Capability::Ci,
                        Capability::Decide,
                        Capability::Run,
                    ],
                    granted,
                    components: contracts::extension::COMPONENTS.map(str::to_owned).to_vec(),
                })
                .await;
            let mut lines = BufReader::new(stdout);
            let mut line = Vec::new();
            loop {
                line.clear();
                let read = tokio::select! {
                    read = read_line(&mut lines, &mut line) => read,
                    () = driven.stop.notified() => break,
                };
                if !matches!(read, Ok(true)) {
                    break;
                }
                match serde_json::from_slice::<FromExtension>(&line) {
                    Ok(message) => {
                        driven.message(message, &mut registered_tx, &calls_tx, &shown_tx);
                    }
                    Err(err) => driven.refuse_malformed_show(&line, &err).await,
                }
            }
            let exit = match tokio::time::timeout(EXIT_WAIT, process.wait()).await {
                Ok(Ok(status)) => Exit::from(status),
                _ => {
                    let _ = process.kill().await;
                    Exit::Unknown
                }
            };
            if let (Exit::Signal(_), Some(log)) = (exit, last_line.as_mut()) {
                use std::io::Write;
                let _ = writeln!(log, "roundup: the process {exit}");
            }
            driven.gone.send_replace(Some(exit));
            let in_flight = std::mem::take(&mut *driven.pending.lock()).len();
            let _ = ended_tx.send(Ended { in_flight, exit });
        });
        Ok(Started {
            child,
            registered,
            calls: Some(calls),
            shown,
            ended,
        })
    }

    fn message(
        &self,
        message: FromExtension,
        registered: &mut Option<oneshot::Sender<Registered>>,
        calls: &mpsc::UnboundedSender<Call>,
        shown: &mpsc::UnboundedSender<Shown>,
    ) {
        match message {
            FromExtension::Registered { actions } => {
                if let Some(tx) = registered.take() {
                    let _ = tx.send(Ok(actions));
                }
            }
            FromExtension::Failed { cause } => {
                if let Some(tx) = registered.take() {
                    let _ = tx.send(Err(if cause.is_empty() {
                        "register failed".into()
                    } else {
                        cause
                    }));
                }
            }
            FromExtension::Result {
                id,
                answer,
                failure,
            } => {
                let waiting = self.pending.lock().remove(&id);
                if let Some(waiting) = waiting {
                    let _ = waiting.send(Ran {
                        answer: Some(answer).filter(|answer| !answer.is_null()),
                        failure,
                    });
                }
            }
            FromExtension::Call { id, path, params } => {
                let _ = calls.send(Call { id, path, params });
            }
            FromExtension::Show { ask, panel } => {
                let _ = shown.send(Shown::Panel { ask, panel });
            }
            FromExtension::Health { note } => {
                let _ = shown.send(Shown::Health { note });
            }
            FromExtension::Decided {
                id,
                answers,
                failure,
                fixable,
            } => {
                let problem =
                    self.decided(&id, answers, failure.map(|cause| Failed { cause, fixable }));
                if let Some(cause) = problem {
                    let _ = shown.send(Shown::Problem { cause });
                }
            }
        }
    }

    fn decided(&self, id: &str, answers: Vec<Value>, failure: Option<Failed>) -> Option<String> {
        let mut deciding = self.deciding.lock();
        let Some(asked) = deciding.get(id) else {
            return Some(format!("decided {id} answers no question the Daemon asked"));
        };
        if let Some(failure) = failure {
            if let Some(asked) = deciding.remove(id) {
                let _ = asked.reply.send(Err(failure));
            }
            return None;
        }
        let parsed: Result<Vec<Answer>, _> =
            answers.into_iter().map(serde_json::from_value).collect();
        let answers = match parsed {
            Ok(answers) => answers,
            Err(err) => {
                let cause = format!("decided {id} is not typed answers: {err}");
                if let Some(asked) = deciding.remove(id) {
                    let _ = asked.reply.send(Err(Failed::unfixable(cause.clone())));
                }
                return Some(cause);
            }
        };
        let fits = answers.len() == asked.questions.len()
            && asked
                .questions
                .iter()
                .all(|q| answers.iter().any(|a| a.answers(q)));
        if !fits {
            let cause = format!("decided {id} does not answer its questions by type");
            if let Some(asked) = deciding.remove(id) {
                let _ = asked.reply.send(Err(Failed::unfixable(cause.clone())));
            }
            return Some(cause);
        }
        if let Some(asked) = deciding.remove(id) {
            let _ = asked.reply.send(Ok(answers));
        }
        None
    }

    pub(super) async fn decide(
        &self,
        point: &str,
        state: String,
        questions: Vec<Question>,
        timeout: std::time::Duration,
    ) -> Result<Vec<Answer>, Failed> {
        let id = format!("d{}", self.next.fetch_add(1, Ordering::Relaxed));
        let (reply, rx) = oneshot::channel();
        self.deciding.lock().insert(
            id.clone(),
            Deciding {
                questions: questions.clone(),
                reply,
            },
        );
        let sent = self
            .send(&ToExtension::Decide {
                id: id.clone(),
                point: point.to_owned(),
                state,
                questions,
            })
            .await;
        if sent.is_err() {
            self.deciding.lock().remove(&id);
            return Err(Failed::unfixable("the Extension is not running"));
        }
        let outcome = tokio::time::timeout(timeout, rx).await;
        self.deciding.lock().remove(&id);
        match outcome {
            Ok(Ok(answers)) => answers,
            Ok(Err(_)) => Err(Failed::unfixable("the Extension ended before it answered")),
            Err(_) => Err(Failed::unfixable(format!(
                "no answer in {} seconds",
                timeout.as_secs()
            ))),
        }
    }

    async fn refuse_malformed_show(&self, line: &[u8], err: &serde_json::Error) {
        let Ok(frame) = serde_json::from_slice::<Value>(line) else {
            return;
        };
        if frame.get("t").and_then(Value::as_str) != Some("show") {
            return;
        }
        let Some(ask) = frame
            .get("ask")
            .and_then(Value::as_u64)
            .and_then(|ask| u32::try_from(ask).ok())
        else {
            return;
        };
        let _ = self
            .send(&ToExtension::Shown {
                ask,
                render: None,
                refused: Some(Refused {
                    code: "invalid".into(),
                    cause: format!("the panel is not one roundup draws: {err}"),
                }),
            })
            .await;
    }

    pub(super) async fn send(&self, message: &ToExtension) -> std::io::Result<()> {
        let mut line = serde_json::to_vec(message)?;
        line.push(b'\n');
        match self.stdin.lock().await.as_mut() {
            Some(stdin) => stdin.write_all(&line).await,
            None => Err(std::io::ErrorKind::BrokenPipe.into()),
        }
    }

    pub(super) async fn run(
        &self,
        name: &str,
        args: Value,
        timeout: std::time::Duration,
    ) -> Option<Result<Ran, ()>> {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = oneshot::channel();
        self.pending.lock().insert(id, tx);
        if self
            .send(&ToExtension::Run {
                id,
                name: name.into(),
                args,
            })
            .await
            .is_err()
        {
            self.pending.lock().remove(&id);
            return None;
        }
        match tokio::time::timeout(timeout, rx).await {
            Ok(Ok(ran)) => Some(Ok(ran)),
            Ok(Err(_)) => None,
            Err(_) => {
                self.pending.lock().remove(&id);
                Some(Err(()))
            }
        }
    }

    pub(super) async fn answer(&self, id: u64, answer: Result<Value, rpc::RpcError>) {
        let message = match answer {
            Ok(result) => ToExtension::CallResult {
                id,
                result: Some(result),
                error: None,
            },
            Err(error) => ToExtension::CallResult {
                id,
                result: None,
                error: Some(CallError {
                    code: error.code,
                    message: error.message,
                }),
            },
        };
        let _ = self.send(&message).await;
    }

    pub(super) fn stop(&self) {
        self.stop.notify_one();
    }

    pub(super) async fn exit(&self) -> Exit {
        let mut gone = self.gone.subscribe();
        let ended = tokio::time::timeout(EXIT_WAIT * 2, gone.wait_for(Option::is_some)).await;
        match ended {
            Ok(Ok(exit)) => exit.unwrap_or(Exit::Unknown),
            _ => Exit::Unknown,
        }
    }

    pub(super) async fn end(&self, reason: StopReason) {
        let _ = self.send(&ToExtension::Stop { reason }).await;
        // Only a drop closes the pipe: `ChildStdin::shutdown` does nothing.
        drop(self.stdin.lock().await.take());
        let mut gone = self.gone.subscribe();
        if tokio::time::timeout(GRACE, gone.wait_for(Option::is_some))
            .await
            .is_err()
        {
            self.stop();
            let _ = gone.wait_for(Option::is_some).await;
        }
    }
}

fn fresh_log(path: &Path) -> Option<std::fs::File> {
    std::fs::create_dir_all(path.parent()?).ok()?;
    std::fs::File::create(path).ok()?;
    std::fs::OpenOptions::new().append(true).open(path).ok()
}

async fn keep_log(mut stderr: tokio::process::ChildStderr, mut file: Option<std::fs::File>) {
    use std::io::Write;
    use tokio::io::AsyncReadExt;
    let mut kept = 0;
    let mut buffer = [0u8; 8192];
    while let Ok(read) = stderr.read(&mut buffer).await {
        if read == 0 {
            break;
        }
        if let Some(out) = file.as_mut().filter(|_| kept < LOG_CAP) {
            let room = usize::try_from(LOG_CAP - kept).unwrap_or(read).min(read);
            if out
                .write_all(buffer.get(..room).unwrap_or_default())
                .is_err()
            {
                file = None;
            }
            kept += u64::try_from(room).unwrap_or(LOG_CAP);
        }
    }
}

async fn read_line(
    reader: &mut BufReader<tokio::process::ChildStdout>,
    line: &mut Vec<u8>,
) -> std::io::Result<bool> {
    let mut any = false;
    loop {
        let buffer = reader.fill_buf().await?;
        if buffer.is_empty() {
            return Ok(any);
        }
        any = true;
        let (take, done) = match memchr::memchr(b'\n', buffer) {
            Some(at) => (at + 1, true),
            None => (buffer.len(), false),
        };
        let room = LINE_CAP.saturating_sub(line.len()).min(take);
        line.extend(buffer.iter().take(room));
        reader.consume(take);
        if done {
            return Ok(true);
        }
    }
}
