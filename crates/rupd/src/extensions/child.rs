//! One Extension's child process: `node` running the runner script, JSON lines over its stdio.

use parking_lot::Mutex;
use std::collections::HashMap;
use std::ffi::OsStr;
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
/// EP15: how long a child gets, after `stop` and a closed stdin, to end before it is killed.
pub(super) const GRACE: std::time::Duration = std::time::Duration::from_secs(5);
/// EP14: the most of a child's stderr kept in its log.
const LOG_CAP: u64 = 256 * 1024;
/// A line longer than this is not the protocol; the rest of it is dropped.
const LINE_CAP: usize = 1 << 20;
const EXIT_WAIT: std::time::Duration = std::time::Duration::from_millis(500);

/// What the child made of one run.
pub(super) struct Ran {
    pub answer: Option<Value>,
    pub failure: Option<String>,
}

/// What `register` declared, or why it did not.
pub(super) type Registered = Result<Vec<Value>, String>;

/// What the child asked of the host: a `$` call to answer.
pub(super) struct Call {
    pub id: u64,
    pub path: String,
    pub params: Value,
}

/// What the child showed: a panel to draw for Ask `ask`, or a line of its own state.
pub(super) enum Shown {
    Panel { ask: u32, panel: Panel },
    Health { note: String },
    Problem { cause: String },
}

struct Deciding {
    questions: Vec<Question>,
    reply: oneshot::Sender<Result<Vec<Answer>, String>>,
}

pub(super) struct Child {
    pub id: u64,
    stdin: tokio::sync::Mutex<ChildStdin>,
    pending: Mutex<HashMap<u64, oneshot::Sender<Ran>>>,
    deciding: Mutex<HashMap<String, Deciding>>,
    next: AtomicU64,
    stop: Notify,
    /// True once the process has ended.
    gone: tokio::sync::watch::Sender<bool>,
}

/// How the process ended: the runs in flight, and its exit code (none when a signal ended it).
pub(super) struct Ended {
    pub in_flight: usize,
    pub code: Option<i32>,
}

/// A started child: the handle, the answer of its `register`, its calls, and its end.
pub(super) struct Started {
    pub child: std::sync::Arc<Child>,
    pub registered: oneshot::Receiver<Registered>,
    pub calls: Option<mpsc::UnboundedReceiver<Call>>,
    pub shown: mpsc::UnboundedReceiver<Shown>,
    pub ended: oneshot::Receiver<Ended>,
}

fn secret_variable(setting: &str) -> String {
    let word = |c: char| {
        if c.is_ascii_alphanumeric() {
            c.to_ascii_uppercase()
        } else {
            '_'
        }
    };
    format!(
        "ROUNDUP_SECRET_{}",
        setting.chars().map(word).collect::<String>()
    )
}

static IDS: AtomicU64 = AtomicU64::new(1);

impl Child {
    pub(super) fn start(
        node: &OsStr,
        folder: &Path,
        module: &Path,
        granted: Vec<Capability>,
        log: Option<&Path>,
        secrets: &[(String, String)],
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
            .envs(
                secrets
                    .iter()
                    .map(|(name, value)| (secret_variable(name), value)),
            )
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()?;
        if let Some(stderr) = process.stderr.take() {
            let file = log.and_then(|path| {
                std::fs::create_dir_all(path.parent()?).ok()?;
                std::fs::File::create(path).ok()
            });
            tokio::spawn(keep_log(stderr, file));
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
            stdin: tokio::sync::Mutex::new(stdin),
            pending: Mutex::default(),
            deciding: Mutex::default(),
            next: AtomicU64::new(1),
            stop: Notify::new(),
            gone: tokio::sync::watch::channel(false).0,
        });
        let (registered_tx, registered) = oneshot::channel();
        let (calls_tx, calls) = mpsc::unbounded_channel();
        let (shown_tx, shown) = mpsc::unbounded_channel();
        let (ended_tx, ended) = oneshot::channel();
        let driven = std::sync::Arc::clone(&child);
        tokio::spawn(async move {
            let mut registered_tx = Some(registered_tx);
            // EP5: first on stdin, before any run or answer can be sent.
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
            // The end of its output is usually its exit; give the code a moment to arrive.
            let code = match tokio::time::timeout(EXIT_WAIT, process.wait()).await {
                Ok(Ok(status)) => status.code(),
                _ => {
                    let _ = process.kill().await;
                    None
                }
            };
            let in_flight = std::mem::take(&mut *driven.pending.lock()).len();
            driven.gone.send_replace(true);
            let _ = ended_tx.send(Ended { in_flight, code });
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
            } => {
                let problem = self.decided(&id, answers, failure);
                if let Some(cause) = problem {
                    let _ = shown.send(Shown::Problem { cause });
                }
            }
        }
    }

    fn decided(&self, id: &str, answers: Vec<Value>, failure: Option<String>) -> Option<String> {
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
                    let _ = asked.reply.send(Err(cause));
                }
                return None;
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
                let _ = asked.reply.send(Err(cause));
            }
            return None;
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
    ) -> Result<Vec<Answer>, String> {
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
            return Err("the Extension is not running".into());
        }
        let outcome = tokio::time::timeout(timeout, rx).await;
        self.deciding.lock().remove(&id);
        match outcome {
            Ok(Ok(answers)) => answers,
            Ok(Err(_)) => Err("the Extension ended before it answered".into()),
            Err(_) => Err(format!("no answer in {} seconds", timeout.as_secs())),
        }
    }

    /// EP8: a `show` whose panel is not a panel (an unknown kind, a missing field) is answered
    /// `refused` with the cause, so its Extension is never left waiting; any other frame this
    /// side does not know is ignored.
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
        self.stdin.lock().await.write_all(&line).await
    }

    /// Runs `name` in the child. `None` when the child ended before it answered.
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

    /// Answers a `$` call of the child.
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

    /// Ends the process now.
    pub(super) fn stop(&self) {
        self.stop.notify_one();
    }

    /// EP15: tells the process to stop, closes its stdin, and kills it if it is still there
    /// after `GRACE`. Returns once the process is gone.
    pub(super) async fn end(&self, reason: StopReason) {
        let _ = self.send(&ToExtension::Stop { reason }).await;
        let _ = self.stdin.lock().await.shutdown().await;
        let mut gone = self.gone.subscribe();
        if tokio::time::timeout(GRACE, gone.wait_for(|gone| *gone))
            .await
            .is_err()
        {
            self.stop();
            let _ = gone.wait_for(|gone| *gone).await;
        }
    }
}

/// EP14: the child's stderr, copied to `file` up to `LOG_CAP` bytes and then only drained.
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

/// Reads one line into `line`, keeping at most `LINE_CAP` bytes of it. `false` at end of input.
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
