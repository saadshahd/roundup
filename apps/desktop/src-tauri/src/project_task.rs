use std::collections::HashMap;
use std::future::Future;
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::Arc;

use rpc::{Client, RpcError, code};
use rupd::data::LockHolder;
use serde::Serialize;
use serde_json::Value;
use tauri::async_runtime::JoinHandle;
use tauri::{AppHandle, Emitter, Runtime};
use tokio::process::ChildStdin;
use tokio::sync::{mpsc, oneshot, watch};
use tokio::time::{
    Duration, Instant, MissedTickBehavior, interval, sleep_until, timeout, timeout_at,
};

use crate::config::Config;
use crate::daemon::{self, OwnedSocket, Started};
use crate::output_window::Window;
use crate::projects::{Project, named_after};
use crate::reopen::GIVE_UP;
use crate::store::Store;

pub(crate) const UPDATE_BOUND: Duration = Duration::from_secs(3);

const PING_MISSES: u8 = 3;
const HOLDER_POLL: Duration = Duration::from_millis(100);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpenCause {
    User,
    Restore,
}

pub(crate) type Reply<T> = oneshot::Sender<Result<T, RpcError>>;
pub(crate) type Commands = mpsc::UnboundedSender<Command>;

pub(crate) struct Access {
    pub client: Arc<Client>,
    pub socket: PathBuf,
    pub secret: daemon::Secret,
    pub run: u64,
}

pub(crate) struct Pump(pub JoinHandle<()>);

impl Drop for Pump {
    fn drop(&mut self) {
        self.0.abort();
    }
}

pub(crate) struct Output {
    pub window: Arc<Window>,
    pub _relay: Pump,
}

pub(crate) enum Attachment {
    Subscription(Pump),
    Output(String, Output),
    Actions(Arc<Client>, Pump, String),
}

pub(crate) enum Command {
    Open {
        cause: OpenCause,
        reply: Reply<Project>,
    },
    Access {
        reply: Reply<Access>,
    },
    Attach {
        run: Option<u64>,
        what: Attachment,
        reply: oneshot::Sender<bool>,
    },
    StopOutput {
        id: String,
    },
    OutputConsumed {
        id: String,
        offset: u64,
    },
    Answerer {
        registration: String,
        reply: Reply<Option<Arc<Client>>>,
    },
    Connection {
        run: u64,
        result: Result<(), RpcError>,
    },
    Confirm {
        reply: Reply<()>,
    },
    Leave {
        reply: oneshot::Sender<()>,
    },
    Exited {
        run: u64,
        code: Option<i32>,
    },
    Closed {
        run: u64,
    },
    Silent {
        run: u64,
    },
    Close {
        done: std::sync::mpsc::Sender<()>,
    },
}

pub(crate) struct Shared {
    pub config: Config,
    pub store: Store,
    runs: tokio::sync::Mutex<u64>,
}

impl Shared {
    pub fn new(config: Config) -> Self {
        let store = Store::new(config.data_dir.clone());
        Self {
            config,
            store,
            runs: tokio::sync::Mutex::new(0),
        }
    }

    pub fn name_of(&self, path: &str) -> Result<String, RpcError> {
        Ok(self
            .store
            .name(path)?
            .unwrap_or_else(|| named_after(Path::new(path))))
    }

    fn project_at(&self, path: &str) -> Result<Project, RpcError> {
        Ok(Project {
            name: self.name_of(path)?,
            path: path.to_owned(),
        })
    }

    async fn start(&self, path: &Path) -> Result<(Started, u64), RpcError> {
        match self.launch(path).await {
            Err(_) if self.silent_holder(path).await.is_some() => Err(RpcError::new(
                code::DAEMON_STUCK,
                format!(
                    "the Daemon that holds {} does not answer; stop it to open the Project",
                    path.display()
                ),
            )),
            launched => launched,
        }
    }

    async fn silent_holder(&self, project: &Path) -> Option<LockHolder> {
        let data = match self.store.dir() {
            Some(dir) => dir.to_path_buf(),
            None => rupd::data::data_dir().ok()?,
        };
        let holder = rupd::data::lock_holder(&data, project)?;
        let settled = async {
            let mut tick = interval(HOLDER_POLL);
            while holder.running() && !daemon::answers(&holder.socket).await {
                tick.tick().await;
            }
        };
        let silent = timeout(self.config.ping_bound, settled).await.is_err();
        silent.then_some(holder)
    }

    pub async fn stop_stuck_daemon(&self, project: &Path) -> Result<(), RpcError> {
        let Some(holder) = self.silent_holder(project).await else {
            return Ok(());
        };
        holder
            .kill()
            .map_err(|err| RpcError::internal(format!("cannot stop the stuck Daemon: {err}")))?;
        let gone = async {
            let mut tick = interval(HOLDER_POLL);
            while holder.running() {
                tick.tick().await;
            }
        };
        timeout(self.config.close_bound, gone).await.map_err(|_| {
            RpcError::internal(format!(
                "the stuck Daemon still runs {:?} after it was stopped",
                self.config.close_bound
            ))
        })
    }

    async fn launch(&self, path: &Path) -> Result<(Started, u64), RpcError> {
        let mut runs = self.runs.lock().await;
        if !path.is_absolute() || !path.is_dir() {
            return Err(RpcError::new(
                code::INVALID_PARAMS,
                format!("not an absolute path to a directory: {}", path.display()),
            ));
        }
        let run = *runs;
        let socket = self
            .config
            .socket_for_run(run)
            .map_err(|error| RpcError::internal(error.to_string()))?;
        let started = daemon::start(&self.config, path, &socket, self.store.dir()).await?;
        *runs = run + 1;
        Ok((started, run))
    }
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "kebab-case")]
enum Unresponsive {
    NotResponding,
    Stuck,
}

#[derive(Clone, Default, Serialize)]
struct DaemonExited {
    path: String,
    code: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    recovery: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    cause: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    reason: Option<Unresponsive>,
}

struct Open {
    client: Arc<Client>,
    _stdin: ChildStdin,
    end: Option<oneshot::Sender<daemon::End>>,
    _pings: Pump,
    socket: OwnedSocket,
    secret: daemon::Secret,
    run: u64,
    subscription: Option<Pump>,
    outputs: HashMap<String, Output>,
    actions: Option<(Arc<Client>, Pump, String)>,
    connected: Option<oneshot::Sender<Result<(), RpcError>>>,
}

#[allow(clippy::large_enum_variant)]
enum Phase {
    Open(Open),
    Exited,
}

type Starting = Pin<Box<dyn Future<Output = Result<(Started, u64), RpcError>> + Send>>;

struct Connecting {
    run: u64,
    answer: oneshot::Receiver<Result<(), RpcError>>,
    deadline: Instant,
}

pub(crate) struct Supervisor<R: Runtime> {
    app: AppHandle<R>,
    shared: Arc<Shared>,
    path: String,
    me: mpsc::WeakUnboundedSender<Command>,
    running: watch::Sender<bool>,
    phase: Phase,
    failures: u8,
    first: bool,
    cause: OpenCause,
    waiters: Vec<Reply<Project>>,
    accesses: Vec<Reply<Access>>,
    starting: Option<Starting>,
    retry: Option<Instant>,
    connecting: Option<Connecting>,
    ending: Option<oneshot::Receiver<()>>,
    silenced: Option<(&'static str, &'static str)>,
}

impl<R: Runtime> Supervisor<R> {
    pub fn new(
        app: AppHandle<R>,
        shared: Arc<Shared>,
        path: String,
        me: mpsc::WeakUnboundedSender<Command>,
        running: watch::Sender<bool>,
    ) -> Self {
        Self {
            app,
            shared,
            path,
            me,
            running,
            phase: Phase::Exited,
            failures: 0,
            first: true,
            cause: OpenCause::User,
            waiters: Vec::new(),
            accesses: Vec::new(),
            starting: None,
            retry: None,
            connecting: None,
            ending: None,
            silenced: None,
        }
    }

    async fn command(&mut self, command: Command) -> ControlFlow<()> {
        match command {
            Command::Open { cause, reply } => self.open(cause, reply),
            Command::Access { reply } => match &self.phase {
                Phase::Open(open) => {
                    let _ = reply.send(Ok(open.access()));
                }
                Phase::Exited if *self.running.borrow() => self.accesses.push(reply),
                Phase::Exited => {
                    let _ = reply.send(Err(exited()));
                }
            },
            Command::Attach { run, what, reply } => {
                let kept = match &mut self.phase {
                    Phase::Open(open) if run.is_none_or(|run| run == open.run) => {
                        open.attach(what);
                        true
                    }
                    _ => false,
                };
                let _ = reply.send(kept);
            }
            Command::StopOutput { id } => {
                if let Phase::Open(open) = &mut self.phase {
                    open.outputs.remove(&id);
                }
            }
            Command::OutputConsumed { id, offset } => {
                if let Phase::Open(open) = &self.phase
                    && let Some(output) = open.outputs.get(&id)
                {
                    output.window.consumed(offset);
                }
            }
            Command::Answerer {
                registration,
                reply,
            } => {
                let _ = reply.send(match &self.phase {
                    Phase::Open(open) => Ok(open
                        .actions
                        .as_ref()
                        .filter(|(_, _, token)| *token == registration)
                        .map(|(client, _, _)| Arc::clone(client))),
                    Phase::Exited => Err(exited()),
                });
            }
            Command::Connection { run, result } => {
                if let Phase::Open(open) = &mut self.phase
                    && open.run == run
                {
                    if result.is_ok() {
                        self.failures = 0;
                    }
                    if let Some(connected) = open.connected.take() {
                        let _ = connected.send(result);
                    }
                }
            }
            Command::Confirm { reply } => match &self.phase {
                Phase::Open(open) => {
                    let client = Arc::clone(&open.client);
                    tauri::async_runtime::spawn(async move {
                        let _ =
                            reply.send(client.request("rail.tree", Value::Null).await.map(drop));
                    });
                }
                Phase::Exited => {
                    let _ = reply.send(Ok(()));
                }
            },
            Command::Leave { reply } => {
                if let Phase::Open(open) = &mut self.phase
                    && open.kill().await
                {
                    self.notify(DaemonExited::default());
                }
                let _ = reply.send(());
                return ControlFlow::Break(());
            }
            Command::Exited { run, code } => self.fail_run(
                run,
                DaemonExited {
                    code,
                    ..Default::default()
                },
            ),
            Command::Closed { run } => {
                self.fail_run(run, because("the Daemon connection closed".to_owned()))
            }
            Command::Silent { run } => {
                if let Phase::Open(open) = &mut self.phase
                    && open.run == run
                {
                    open.kill().await;
                    self.silenced = Some(("did not answer daemon.ping", "daemon.ping"));
                    self.fail_run(
                        run,
                        DaemonExited {
                            reason: Some(Unresponsive::NotResponding),
                            ..Default::default()
                        },
                    );
                }
            }
            Command::Close { done } => {
                self.starting = None;
                self.end_run();
                if let Some(gone) = self.ending.take() {
                    let _ = gone.await;
                }
                drop(done);
                return ControlFlow::Break(());
            }
        }
        ControlFlow::Continue(())
    }

    fn open(&mut self, cause: OpenCause, reply: Reply<Project>) {
        if matches!(self.phase, Phase::Open(_)) {
            let _ = reply.send(self.shared.project_at(&self.path));
            return;
        }
        let settling = self.starting.is_some() || !self.waiters.is_empty();
        self.waiters.push(reply);
        if settling {
            return;
        }
        if self.first {
            self.cause = cause;
        }
        self.failures = 0;
        self.retry = None;
        self.begin_attempt();
    }

    fn begin_attempt(&mut self) {
        self.running.send_replace(true);
        let shared = Arc::clone(&self.shared);
        let path = PathBuf::from(&self.path);
        self.starting = Some(Box::pin(async move { shared.start(&path).await }));
    }

    fn started(&mut self, result: Result<(Started, u64), RpcError>) -> ControlFlow<()> {
        let first = std::mem::replace(&mut self.first, false);
        if let Some((reason, step)) = self.silenced.take() {
            match &result {
                Ok((started, _)) => log::warn!(
                    target: "roundup::shell",
                    "ended a Daemon: {reason}; last step {step}; replacement pid {}",
                    started.child.id().map_or_else(|| "unknown".to_owned(), |pid| pid.to_string())
                ),
                Err(_) => log::warn!(
                    target: "roundup::shell",
                    "ended a Daemon: {reason}; last step {step}; no replacement started"
                ),
            }
        }
        match result {
            Ok((started, run)) => {
                let recovering = self.waiters.is_empty();
                let (connected, answer) = oneshot::channel();
                let me = self.me.clone();
                let end = daemon::watch_exit(started.child, move |code| {
                    if let Some(me) = me.upgrade() {
                        let _ = me.send(Command::Exited { run, code });
                    }
                });
                let client = Arc::new(started.client);
                self.phase = Phase::Open(Open {
                    _pings: ping(
                        Arc::clone(&client),
                        self.shared.config.ping_bound,
                        run,
                        self.me.clone(),
                    ),
                    client,
                    _stdin: started.stdin,
                    end: Some(end),
                    socket: started.socket,
                    secret: started.secret,
                    run,
                    subscription: None,
                    outputs: HashMap::new(),
                    actions: None,
                    connected: (!first).then_some(connected),
                });
                if let Phase::Open(open) = &self.phase {
                    for reply in self.accesses.drain(..) {
                        let _ = reply.send(Ok(open.access()));
                    }
                }
                if !first {
                    self.connecting = Some(Connecting {
                        run,
                        answer,
                        deadline: Instant::now() + self.shared.config.call_bound,
                    });
                    if recovering {
                        self.notify(DaemonExited {
                            recovery: Some("connecting"),
                            ..Default::default()
                        });
                    }
                }
                let project = self.shared.project_at(&self.path);
                for waiter in self.waiters.drain(..) {
                    let _ = waiter.send(project.clone());
                }
            }
            Err(err) if err.code == code::DAEMON_STUCK => {
                self.failures = GIVE_UP;
                self.notify(DaemonExited {
                    reason: Some(Unresponsive::Stuck),
                    ..Default::default()
                });
                self.stop_starting(&err);
                self.settle(Err(err));
            }
            Err(err) => {
                if first {
                    self.settle(Err(err.clone()));
                    if self.cause == OpenCause::User {
                        self.stop_starting(&err);
                        return ControlFlow::Break(());
                    }
                }
                let was_down = self.failures >= GIVE_UP;
                self.failures = (self.failures + 1).min(GIVE_UP);
                if self.waiters.is_empty() && !was_down {
                    let recovery = (self.failures < GIVE_UP).then_some("waiting");
                    self.notify(DaemonExited {
                        recovery,
                        ..because(err.message.clone())
                    });
                }
                self.retry = Some(Instant::now() + self.shared.config.reopen_wait(self.failures));
                if self.failures >= GIVE_UP {
                    self.stop_starting(&err);
                    self.settle(Err(err));
                }
            }
        }
        ControlFlow::Continue(())
    }

    fn stop_starting(&mut self, err: &RpcError) {
        self.running.send_replace(false);
        for reply in self.accesses.drain(..) {
            let _ = reply.send(Err(err.clone()));
        }
    }

    fn settle(&mut self, result: Result<Project, RpcError>) {
        for waiter in self.waiters.drain(..) {
            let _ = waiter.send(result.clone());
        }
    }

    fn connection(
        &mut self,
        run: u64,
        result: Result<
            Result<Result<(), RpcError>, oneshot::error::RecvError>,
            tokio::time::error::Elapsed,
        >,
    ) {
        match result {
            Ok(Ok(Ok(()))) => {}
            Ok(Ok(Err(err))) => {
                self.silenced = Some(("connection failed", "connect"));
                self.fail_run(run, because(err.message))
            }
            Ok(Err(_)) => {}
            Err(_) => {
                self.silenced = Some(("connection did not become ready", "connect"));
                self.fail_run(
                    run,
                    because("Daemon connection did not become ready".to_owned()),
                )
            }
        }
    }

    fn fail_run(&mut self, run: u64, exit: DaemonExited) {
        if !matches!(&self.phase, Phase::Open(open) if open.run == run) {
            return;
        }
        self.end_run();
        self.running.send_replace(false);
        self.connecting = None;
        let was_down = self.failures >= GIVE_UP;
        self.failures = (self.failures + 1).min(GIVE_UP);
        let recovery = (self.failures < GIVE_UP).then_some("waiting");
        if !was_down {
            self.notify(DaemonExited { recovery, ..exit });
        }
        self.retry = Some(Instant::now() + self.shared.config.reopen_wait(self.failures));
    }

    fn end_run(&mut self) {
        if let Phase::Open(mut open) = std::mem::replace(&mut self.phase, Phase::Exited) {
            self.ending = open.end(self.shared.config.close_bound);
        }
    }

    fn notify(&self, exit: DaemonExited) {
        let path = self.path.clone();
        if let Err(err) = self
            .app
            .emit("daemon-exited", DaemonExited { path, ..exit })
        {
            crate::diagnostics::failure("report Daemon recovery", &err);
        }
    }
}

impl Open {
    fn end(&mut self, within: Duration) -> Option<oneshot::Receiver<()>> {
        let (gone, ended) = oneshot::channel();
        self.end
            .take()?
            .send(daemon::End { within, gone })
            .ok()
            .map(|()| ended)
    }

    async fn kill(&mut self) -> bool {
        match self.end(Duration::ZERO) {
            Some(gone) => {
                let _ = timeout(UPDATE_BOUND, gone).await;
                true
            }
            None => false,
        }
    }

    fn access(&self) -> Access {
        Access {
            client: Arc::clone(&self.client),
            socket: self.socket.path().to_path_buf(),
            secret: self.secret.clone(),
            run: self.run,
        }
    }

    fn attach(&mut self, what: Attachment) {
        match what {
            Attachment::Subscription(pump) => self.subscription = Some(pump),
            Attachment::Output(id, output) => {
                self.outputs.insert(id, output);
            }
            Attachment::Actions(client, pump, registration) => {
                self.actions = Some((client, pump, registration));
            }
        }
    }
}

fn because(cause: String) -> DaemonExited {
    DaemonExited {
        cause: Some(cause),
        ..Default::default()
    }
}

fn ping(
    client: Arc<Client>,
    bound: Duration,
    run: u64,
    me: mpsc::WeakUnboundedSender<Command>,
) -> Pump {
    Pump(tauri::async_runtime::spawn(async move {
        let mut missed = 0;
        let mut tick = interval(bound);
        tick.set_missed_tick_behavior(MissedTickBehavior::Delay);
        while missed < PING_MISSES {
            tick.tick().await;
            missed = match timeout(bound, client.request("daemon.ping", Value::Null)).await {
                Ok(Ok(_)) => 0,
                _ => missed + 1,
            };
        }
        if let Some(me) = me.upgrade() {
            let _ = me.send(Command::Silent { run });
        }
    }))
}

fn exited() -> RpcError {
    RpcError::internal("the Daemon has exited")
}

async fn started(starting: &mut Option<Starting>) -> Result<(Started, u64), RpcError> {
    match starting.as_mut() {
        Some(starting) => starting.await,
        None => std::future::pending().await,
    }
}

async fn retry_due(at: Option<Instant>) {
    match at {
        Some(at) => sleep_until(at).await,
        None => std::future::pending().await,
    }
}

type Answered =
    Result<Result<Result<(), RpcError>, oneshot::error::RecvError>, tokio::time::error::Elapsed>;

async fn answered(connecting: &mut Option<Connecting>) -> (u64, Answered) {
    let Some(connecting) = connecting.as_mut() else {
        return std::future::pending().await;
    };
    (
        connecting.run,
        timeout_at(connecting.deadline, &mut connecting.answer).await,
    )
}

pub(crate) async fn supervise<R: Runtime>(
    mut task: Supervisor<R>,
    mut commands: mpsc::UnboundedReceiver<Command>,
) {
    loop {
        tokio::select! {
            biased;
            command = commands.recv() => match command {
                None => return,
                Some(command) => {
                    if task.command(command).await.is_break() {
                        return;
                    }
                }
            },
            result = started(&mut task.starting), if task.starting.is_some() => {
                task.starting = None;
                if task.started(result).is_break() {
                    return;
                }
            }
            () = retry_due(task.retry), if task.retry.is_some() => {
                task.retry = None;
                task.begin_attempt();
            }
            (run, result) = answered(&mut task.connecting), if task.connecting.is_some() => {
                task.connecting = None;
                task.connection(run, result);
            }
        }
    }
}
