#![allow(clippy::disallowed_methods)]

use crate::Unpoisoned;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use contracts::Event;
use indexmap::IndexMap;
use rpc::{BinaryFrame, RpcError, code};
use serde::Serialize;
use serde_json::{Value, json};
use tauri::ipc::{Channel, InvokeResponseBody};
use tauri::{AppHandle, Runtime};
use tokio::sync::{mpsc, oneshot, watch};
use tokio::time::{Duration, timeout};

use crate::config::Config;
use crate::daemon;
use crate::output_window::Window;
use crate::project_task::{
    Access, Attachment, Command, Commands, OpenCause, Output, Pump, Reply, Shared, Supervisor,
    UPDATE_BOUND, supervise,
};

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Project {
    pub name: String,
    pub path: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Listed {
    pub name: String,
    pub path: String,
    pub running: bool,
}

const NAME_LIMIT: usize = 40;

struct Slot {
    commands: Commands,
    running: watch::Receiver<bool>,
}

#[derive(Default)]
struct Projects {
    slots: Mutex<IndexMap<String, Slot>>,
}

impl Projects {
    fn slots(&self) -> MutexGuard<'_, IndexMap<String, Slot>> {
        self.slots.lock().unpoisoned()
    }

    fn listed(&self) -> Vec<(String, bool)> {
        self.slots()
            .iter()
            .filter(|(_, slot)| !slot.commands.is_closed())
            .map(|(path, slot)| (path.clone(), *slot.running.borrow()))
            .collect()
    }

    fn commands(&self) -> Vec<(String, Commands)> {
        self.slots()
            .iter()
            .filter(|(_, slot)| !slot.commands.is_closed())
            .map(|(path, slot)| (path.clone(), slot.commands.clone()))
            .collect()
    }

    fn send(&self, path: &str, command: Command) -> Result<(), RpcError> {
        match self.slots().get(path) {
            Some(slot) => slot.commands.send(command).map_err(|_| not_open(path)),
            None => Err(not_open(path)),
        }
    }

    fn open(
        &self,
        path: &str,
        open: Command,
        spawn: impl FnOnce(
            mpsc::UnboundedReceiver<Command>,
            watch::Sender<bool>,
            mpsc::WeakUnboundedSender<Command>,
        ),
    ) -> Result<(), RpcError> {
        let mut slots = self.slots();
        if let Some(slot) = slots.get(path)
            && !slot.commands.is_closed()
        {
            return slot.commands.send(open).map_err(|_| not_open(path));
        }
        slots.shift_remove(path);
        let (commands, receiver) = mpsc::unbounded_channel();
        let (running_tx, running) = watch::channel(true);
        commands.send(open).map_err(|_| not_open(path))?;
        spawn(receiver, running_tx, commands.downgrade());
        slots.insert(path.to_owned(), Slot { commands, running });
        Ok(())
    }

    fn remove(&self, path: &str) -> Option<Commands> {
        let slot = self.slots().shift_remove(path)?;
        (!slot.commands.is_closed()).then_some(slot.commands)
    }

    fn take_all(&self) -> Vec<Commands> {
        std::mem::take(&mut *self.slots())
            .into_values()
            .map(|slot| slot.commands)
            .collect()
    }
}

type Opening = Result<oneshot::Receiver<Result<Project, RpcError>>, RpcError>;

pub(crate) struct Restoring(Vec<(PathBuf, Opening)>);

pub struct AppState {
    shared: Arc<Shared>,
    output_window: Arc<tokio::sync::Semaphore>,
    closed: AtomicBool,
    projects: Projects,
}

impl AppState {
    pub fn new(config: Config) -> Self {
        Self {
            shared: Arc::new(Shared::new(config)),
            output_window: crate::output_window::app_window(),
            closed: AtomicBool::new(false),
            projects: Projects::default(),
        }
    }

    pub fn use_data_dir(&self, dir: PathBuf) -> Result<(), RpcError> {
        self.shared.store.use_dir(dir);
        self.shared.store.load()
    }

    pub fn recent_projects(&self) -> Result<Vec<String>, RpcError> {
        self.shared.store.recent_projects()
    }

    pub(crate) fn config(&self) -> &Config {
        &self.shared.config
    }

    pub async fn claude_binary(
        &self,
        on_late: impl FnOnce() + Send + 'static,
    ) -> Option<crate::facts::ClaudeBinary> {
        crate::facts::claude_binary(&self.shared.config, on_late).await
    }

    pub async fn gh_status(
        &self,
        on_late: impl FnOnce() + Send + 'static,
    ) -> Option<crate::facts::GhStatus> {
        crate::facts::gh_status(&self.shared.config, on_late).await
    }

    pub async fn opencode_binary(
        &self,
        on_late: impl FnOnce() + Send + 'static,
    ) -> Option<crate::facts::OpencodeBinary> {
        crate::facts::opencode_binary(&self.shared.config, on_late).await
    }

    pub fn projects(&self) -> Result<Vec<Listed>, RpcError> {
        self.shared.store.load()?;
        self.projects
            .listed()
            .into_iter()
            .map(|(path, running)| {
                Ok(Listed {
                    name: self.shared.name_of(&path)?,
                    path,
                    running,
                })
            })
            .collect()
    }

    pub async fn open_project<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        path: &Path,
    ) -> Result<Project, RpcError> {
        let answer = self.begin_open(app, path, OpenCause::User)?;
        self.finish_open(path, OpenCause::User, answer).await
    }

    pub async fn restore<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        feedback: impl FnMut(String),
    ) -> Result<(), RpcError> {
        let begun = self.begin_restore(app)?;
        self.finish_restore(begun, feedback).await
    }

    pub(crate) fn begin_restore<R: Runtime>(
        &self,
        app: &AppHandle<R>,
    ) -> Result<Restoring, RpcError> {
        Ok(Restoring(
            self.shared
                .store
                .open_paths()?
                .into_iter()
                .map(PathBuf::from)
                .filter(|path| path.is_dir())
                .map(|path| {
                    let answer = self.begin_open(app, &path, OpenCause::Restore);
                    (path, answer)
                })
                .collect(),
        ))
    }

    pub(crate) async fn finish_restore(
        &self,
        begun: Restoring,
        mut feedback: impl FnMut(String),
    ) -> Result<(), RpcError> {
        for (path, answer) in begun.0 {
            let opened = match answer {
                Ok(answer) => self.finish_open(&path, OpenCause::Restore, answer).await,
                Err(err) => Err(err),
            };
            if let Err(err) = opened
                && err.code != code::DAEMON_STUCK
            {
                feedback(self.report_project_failure("restore Project", &path, &err)?);
            }
        }
        self.save_open()
    }

    pub(crate) fn report_project_failure(
        &self,
        operation: &str,
        path: &Path,
        error: &RpcError,
    ) -> Result<String, RpcError> {
        let name = self.shared.name_of(&path.display().to_string())?;
        Ok(crate::diagnostics::report(
            &format!("{operation} \"{name}\""),
            &error.message,
        ))
    }

    fn begin_open<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        path: &Path,
        cause: OpenCause,
    ) -> Result<oneshot::Receiver<Result<Project, RpcError>>, RpcError> {
        self.shared.store.load()?;
        let key = path.display().to_string();
        if self.closed.load(Ordering::SeqCst) {
            return Err(not_open(&key));
        }
        let (reply, answer) = oneshot::channel();
        let (app, shared, task_path) = (app.clone(), Arc::clone(&self.shared), key.clone());
        self.projects.open(
            &key,
            Command::Open { cause, reply },
            move |commands, running, me| {
                let task = Supervisor::new(app, shared, task_path, me, running);
                tauri::async_runtime::spawn(supervise(task, commands));
            },
        )?;
        Ok(answer)
    }

    async fn finish_open(
        &self,
        path: &Path,
        cause: OpenCause,
        answer: oneshot::Receiver<Result<Project, RpcError>>,
    ) -> Result<Project, RpcError> {
        let key = path.display().to_string();
        match answer.await.unwrap_or_else(|_| Err(not_open(&key))) {
            Ok(project) => {
                self.save_open()?;
                if cause == OpenCause::User {
                    self.shared.store.record_recent(&project.path)?;
                }
                Ok(project)
            }
            Err(err) => {
                if cause == OpenCause::Restore || err.code == code::DAEMON_STUCK {
                    self.save_open()?;
                }
                Err(err)
            }
        }
    }

    async fn ask<T>(
        &self,
        path: &str,
        command: impl FnOnce(Reply<T>) -> Command,
    ) -> Result<T, RpcError> {
        let (reply, answer) = oneshot::channel();
        self.projects.send(path, command(reply))?;
        answer.await.unwrap_or_else(|_| Err(not_open(path)))
    }

    async fn access(&self, path: &str) -> Result<Access, RpcError> {
        self.ask(path, |reply| Command::Access { reply }).await
    }

    async fn attach(&self, path: &str, run: Option<u64>, what: Attachment) -> bool {
        let (reply, answer) = oneshot::channel();
        let command = Command::Attach { run, what, reply };
        self.projects.send(path, command).is_ok() && answer.await.unwrap_or(false)
    }

    pub async fn rpc(&self, path: &str, method: &str, params: Value) -> Result<Value, RpcError> {
        if matches!(
            method,
            "daemon.getNaming" | "daemon.setNaming" | "daemon.getReporting" | "daemon.setReporting"
        ) {
            let root = self.shared.store.dir().ok_or_else(|| {
                RpcError::internal("App data folder is unavailable; reopen Settings to retry.")
            })?;
            return daemon::global_settings(root, method, params);
        }
        let Access { client, run, .. } = self.access(path).await?;
        let bound = bound_of(&self.shared.config, method, &params);
        let result = self
            .bounded_by(bound, method, client.request(method, params))
            .await;
        if matches!(&result, Err(err) if err.code == code::NOT_SENT) {
            let _ = self.projects.send(path, Command::Closed { run });
        }
        result
    }

    pub async fn link_read(&self, path: &str, url: &str) -> Result<Value, RpcError> {
        let Access { socket, secret, .. } = self.access(path).await?;
        let client = secret
            .connect(&socket, &named_after(Path::new(path)), "read a link")
            .await?;
        let ext = contracts::IdentifyParams {
            actor: contracts::Actor {
                kind: contracts::ActorKind::Ext,
                id: "app".into(),
                parent: None,
            },
        };
        self.bounded("daemon.identify", client.request("daemon.identify", ext))
            .await?;
        self.bounded(
            "link.read",
            client.request("link.read", serde_json::json!({ "url": url })),
        )
        .await
    }

    pub async fn subscribe(
        &self,
        path: &str,
        channel: Channel<Event>,
        params: Option<contracts::SubscribeParams>,
    ) -> Result<u64, RpcError> {
        let Access {
            socket,
            secret,
            run,
            ..
        } = self.access(path).await?;
        let result = self
            .subscribe_run(path, channel, params, (socket, secret), run)
            .await;
        let connection = Command::Connection {
            run,
            result: result.clone().map(|_| ()),
        };
        let _ = self.projects.send(path, connection);
        result
    }

    async fn subscribe_run(
        &self,
        path: &str,
        channel: Channel<Event>,
        params: Option<contracts::SubscribeParams>,
        (socket, secret): (PathBuf, crate::daemon::Secret),
        run: u64,
    ) -> Result<u64, RpcError> {
        let mut events = secret
            .connect(
                &socket,
                &named_after(Path::new(path)),
                "subscribe to events",
            )
            .await?;
        let answer = self
            .bounded(
                "events.subscribe",
                events.request("events.subscribe", params),
            )
            .await?;
        let head = answer.get("head").and_then(Value::as_u64).unwrap_or(0);
        let pump = Pump(tauri::async_runtime::spawn(async move {
            while let Some(event) = events.next_event().await {
                if channel.send(event).is_err() {
                    return;
                }
            }
        }));
        if self
            .attach(path, Some(run), Attachment::Subscription(pump))
            .await
        {
            Ok(head)
        } else {
            Err(RpcError::internal("the Daemon went away while subscribing"))
        }
    }

    pub async fn terminal_output(
        &self,
        path: &str,
        id: &str,
        channel: Channel<InvokeResponseBody>,
    ) -> Result<u64, RpcError> {
        let Access { socket, secret, .. } = self.access(path).await?;
        let mut client = secret
            .connect(
                &socket,
                &named_after(Path::new(path)),
                "stream Terminal output",
            )
            .await?;
        let frames = client
            .take_binary_output()
            .ok_or_else(|| RpcError::internal("the output intake was already taken"))?;
        let started = self
            .bounded(
                "terminal.output",
                client.request("terminal.output", json!({ "id": id, "binary": true })),
            )
            .await?;
        let first = started
            .get("offset")
            .and_then(Value::as_u64)
            .ok_or_else(|| RpcError::internal("terminal.output answered no offset"))?;
        let handle = started
            .get("handle")
            .and_then(Value::as_u64)
            .and_then(|handle| u32::try_from(handle).ok())
            .ok_or_else(|| RpcError::internal("terminal.output answered no handle"))?;
        let window = Arc::new(Window::new(Arc::clone(&self.output_window)));
        let relayed = Arc::clone(&window);
        let pump = Pump(tauri::async_runtime::spawn(async move {
            let _client = client;
            relay(frames, handle, first, &relayed, |body| {
                channel.send(body).is_ok()
            })
            .await;
        }));
        if self
            .attach(
                path,
                None,
                Attachment::Output(
                    id.to_owned(),
                    Output {
                        window,
                        _relay: pump,
                    },
                ),
            )
            .await
        {
            Ok(first)
        } else {
            Err(RpcError::internal("the Daemon went away while subscribing"))
        }
    }

    pub async fn action_serve(
        &self,
        path: &str,
        channel: Channel<Value>,
        registration: String,
    ) -> Result<(), RpcError> {
        let Access { socket, secret, .. } = self.access(path).await?;
        let mut client = secret
            .connect(&socket, &named_after(Path::new(path)), "take requests")
            .await?;
        let mut requests = client
            .take_requests()
            .ok_or_else(|| RpcError::internal("the request intake was already taken"))?;
        self.bounded("action.serve", client.request("action.serve", Value::Null))
            .await?;
        let client = Arc::new(client);
        let pump = Pump(tauri::async_runtime::spawn(async move {
            while let Some(request) = requests.recv().await {
                if channel.send(request).is_err() {
                    return;
                }
            }
            let _ = channel.send(serde_json::json!({"method":"action.closed"}));
        }));
        if self
            .attach(path, None, Attachment::Actions(client, pump, registration))
            .await
        {
            Ok(())
        } else {
            Err(not_open(path))
        }
    }

    pub async fn action_answer(
        &self,
        path: &str,
        registration: &str,
        line: Value,
    ) -> Result<(), RpcError> {
        let client = self
            .ask(path, |reply| Command::Answerer {
                registration: registration.to_owned(),
                reply,
            })
            .await?;
        client
            .ok_or_else(|| RpcError::internal("no action answerer is registered"))?
            .reply(&line)
            .await
    }

    pub fn terminal_output_consumed(&self, path: &str, id: &str, offset: u64) {
        self.projects
            .send(
                path,
                Command::OutputConsumed {
                    id: id.to_owned(),
                    offset,
                },
            )
            .ok();
    }

    pub fn terminal_output_stop(&self, path: &str, id: &str) -> Result<(), RpcError> {
        self.projects
            .send(path, Command::StopOutput { id: id.to_owned() })
    }

    pub fn close_project(&self, path: &str) -> Result<(), RpcError> {
        let commands = self.projects.remove(path).ok_or_else(|| not_open(path))?;
        let (done, _) = std::sync::mpsc::channel();
        let _ = commands.send(Command::Close { done });
        self.save_open()
    }

    pub async fn stop_stuck_daemon(&self, path: &Path) -> Result<(), RpcError> {
        self.shared.stop_stuck_daemon(path).await
    }

    pub fn rename_project(
        &self,
        path: &str,
        name: &str,
        base: Option<&str>,
    ) -> Result<Project, RpcError> {
        if !self.projects.listed().iter().any(|(open, _)| open == path) {
            return Err(not_open(path));
        }
        let trimmed = name.trim();
        if name.contains(['\n', '\r']) || trimmed.chars().count() > NAME_LIMIT {
            return Err(RpcError::new(
                code::INVALID_PARAMS,
                format!("a name is 1 to {NAME_LIMIT} characters on one line"),
            ));
        }
        let name = self.shared.store.set_name(
            path,
            (!trimmed.is_empty()).then(|| trimmed.to_owned()),
            base,
            &named_after(Path::new(path)),
        )?;
        Ok(Project {
            path: path.to_owned(),
            name,
        })
    }

    pub async fn exit_for_update(&self) -> Result<(), RpcError> {
        let open = self.projects.commands();
        for (path, commands) in &open {
            let (reply, answer) = oneshot::channel();
            if commands.send(Command::Confirm { reply }).is_err() {
                continue;
            }
            match timeout(UPDATE_BOUND, answer).await {
                Ok(Ok(Ok(()))) => {}
                Ok(Ok(Err(err))) => {
                    return Err(RpcError::internal(format!(
                        "the Daemon of {path} could not be left safely: {}",
                        err.message
                    )));
                }
                Ok(Err(_)) => {}
                Err(_) => {
                    return Err(RpcError::internal(format!(
                        "the Daemon of {path} did not answer within {UPDATE_BOUND:?}"
                    )));
                }
            }
        }
        self.closed.store(true, Ordering::SeqCst);
        let mut left = Vec::new();
        for (_, commands) in &open {
            let (reply, done) = oneshot::channel();
            if commands.send(Command::Leave { reply }).is_ok() {
                left.push(done);
            }
        }
        for done in left {
            let _ = done.await;
        }
        Ok(())
    }

    pub fn close(&self) {
        self.closed.store(true, Ordering::SeqCst);
        let (done, ended) = std::sync::mpsc::channel::<()>();
        for commands in self.projects.take_all() {
            let _ = commands.send(Command::Close { done: done.clone() });
        }
        drop(done);
        let _ = ended.recv_timeout(self.shared.config.close_bound + Duration::from_secs(1));
    }

    fn save_open(&self) -> Result<(), RpcError> {
        let paths = self
            .projects
            .listed()
            .into_iter()
            .map(|(path, _)| path)
            .collect();
        self.shared.store.set_open(paths)
    }

    async fn bounded<T>(
        &self,
        method: &str,
        call: impl Future<Output = Result<T, RpcError>>,
    ) -> Result<T, RpcError> {
        let bound = bound_of(&self.shared.config, method, &Value::Null);
        self.bounded_by(bound, method, call).await
    }

    async fn bounded_by<T>(
        &self,
        bound: Duration,
        method: &str,
        call: impl Future<Output = Result<T, RpcError>>,
    ) -> Result<T, RpcError> {
        timeout(bound, call)
            .await
            .map_err(|_| unanswered(method, bound))?
    }
}

async fn relay(
    mut frames: mpsc::Receiver<BinaryFrame>,
    handle: u32,
    first: u64,
    window: &Window,
    mut send: impl FnMut(InvokeResponseBody) -> bool,
) {
    let mut next = first;
    while let Some(frame) = frames.recv().await {
        if let BinaryFrame::Bytes(chunk) = &frame {
            let len = chunk.bytes.len();
            window.admit(chunk.offset + len as u64, len).await;
        }
        if !hand_on(&mut next, handle, frame, &mut send) {
            return;
        }
    }
}

fn hand_on(
    next: &mut u64,
    handle: u32,
    frame: BinaryFrame,
    mut send: impl FnMut(InvokeResponseBody) -> bool,
) -> bool {
    let (to, bytes) = match frame {
        BinaryFrame::Bytes(chunk) if chunk.handle == handle => (chunk.offset, Some(chunk.bytes)),
        BinaryFrame::Bytes(_) => return false,
        BinaryFrame::Gap(gap) => (gap.to, None),
    };
    if to != *next {
        let gap = json!({ "gap": { "from": *next, "to": to } }).to_string();
        if !send(InvokeResponseBody::Json(gap)) {
            return false;
        }
        *next = to;
    }
    let Some(bytes) = bytes else { return true };
    *next += bytes.len() as u64;
    send(InvokeResponseBody::Raw(bytes))
}

fn writes_nothing(method: &str) -> bool {
    const READS: [&str; 22] = [
        "list",
        "get",
        "read",
        "tree",
        "describe",
        "digest",
        "context",
        "extras",
        "instructions",
        "skills",
        "snapshot",
        "screen",
        "search",
        "history",
        "touched",
        "worktreeState",
        "comments",
        "getHistory",
        "listHanded",
        "preview",
        "ownedChanges",
        "compareFile",
    ];
    method
        .split_once('.')
        .is_some_and(|(_, name)| READS.contains(&name))
}

fn bound_of(config: &Config, method: &str, params: &Value) -> Duration {
    match method {
        "agent.restartMode" | "agent.prompt" => config.receipt_call_bound,
        "rail.startDoor" if params.get("prompt").is_some_and(|prompt| !prompt.is_null()) => {
            config.receipt_call_bound
        }
        _ => config.call_bound,
    }
}

fn unanswered(method: &str, bound: Duration) -> RpcError {
    if writes_nothing(method) {
        RpcError::internal(format!("no reply to {method} within {bound:?}"))
    } else {
        RpcError::internal(format!(
            "no reply to {method} within {bound:?}; whether the Daemon applied it is unknown"
        ))
    }
}

pub(crate) fn not_open(path: &str) -> RpcError {
    if path.is_empty() {
        return RpcError::conflict("Open a Project first");
    }
    RpcError::conflict(format!("no Project is open at {path}"))
}

pub(crate) fn named_after(path: &Path) -> String {
    let reached = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    reached.file_name().map_or_else(
        || reached.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const BOUND: Duration = Duration::from_secs(5);

    #[test]
    fn u5301b_a_timed_out_read_says_the_daemon_did_not_answer() {
        for method in ["todo.list", "pad.list", "rail.tree"] {
            let message = unanswered(method, BOUND).message;
            assert!(message.starts_with(&format!("no reply to {method} within")));
            assert!(!message.contains("unknown"), "{message}");
        }
    }

    #[test]
    fn oc13154a_a_timed_out_owned_changes_read_does_not_claim_an_unknown_outcome() {
        for method in ["agent.ownedChanges", "agent.compareFile"] {
            let message = unanswered(method, BOUND).message;
            assert!(message.starts_with(&format!("no reply to {method} within")));
            assert!(!message.contains("unknown"), "{message}");
        }
    }

    #[test]
    fn a7498b_a_call_that_waits_for_a_receipt_outlasts_the_daemon() {
        let config = Config::locate(None, Path::new("/x/app"), Path::new("/tmp"), 1).unwrap();
        let waits = agents::FIRST_PROMPT_BOUND + agents::STEER_BOUND + agents::RECEIPT_BOUND;
        let with_prompt = json!({ "id": "a", "prompt": "go" });
        for method in ["agent.prompt", "agent.restartMode", "rail.startDoor"] {
            assert!(bound_of(&config, method, &with_prompt) > waits, "{method}");
        }
        assert_eq!(
            bound_of(&config, "rail.rename", &Value::Null),
            config.call_bound
        );
    }

    #[test]
    fn a7498c_a_promptless_door_start_is_unanswered_after_the_call_bound() {
        let config = Config::locate(None, Path::new("/x/app"), Path::new("/tmp"), 1).unwrap();
        let bound = |params| bound_of(&config, "rail.startDoor", &params);
        assert_eq!(bound(json!({ "id": "a" })), config.call_bound);
        assert_eq!(
            bound(json!({ "id": "a", "prompt": null })),
            config.call_bound
        );
        assert_eq!(
            bound(json!({ "id": "a", "prompt": "go" })),
            config.receipt_call_bound
        );
    }

    #[test]
    fn u5301b_a_timed_out_mutation_stays_unknown() {
        for method in ["rail.remove", "todo.create"] {
            assert!(
                unanswered(method, BOUND)
                    .message
                    .contains("whether the Daemon applied it is unknown")
            );
        }
    }

    #[test]
    fn tf8931b_shell_hands_the_frame_on_without_copying() {
        let bytes: Vec<u8> = (0..8192).map(|n| n as u8).collect();
        let at = bytes.as_ptr();
        let frame = BinaryFrame::Bytes(rpc::output_frame::Chunk {
            handle: 3,
            offset: 40,
            bytes,
        });
        let mut next = 40;
        let mut sent = None;
        let counted = allocation_counter::measure(|| {
            assert!(hand_on(&mut next, 3, frame, |body| {
                sent = Some(body);
                true
            }));
        });
        assert_eq!(counted.count_total, 0);
        assert_eq!(next, 40 + 8192);
        let Some(InvokeResponseBody::Raw(raw)) = sent else {
            panic!("the bytes go as a raw body")
        };
        assert_eq!(raw.as_ptr(), at);
    }

    #[test]
    fn tf8931b_a_gap_goes_first_as_json_then_the_bytes() {
        let mut next = 10;
        let mut sent = Vec::new();
        let frame = BinaryFrame::Bytes(rpc::output_frame::Chunk {
            handle: 3,
            offset: 25,
            bytes: b"ab".to_vec(),
        });
        assert!(hand_on(&mut next, 3, frame, |body| {
            sent.push(body);
            true
        }));
        assert_eq!(next, 27);
        assert!(
            matches!(&sent[0], InvokeResponseBody::Json(gap) if gap == r#"{"gap":{"from":10,"to":25}}"#)
        );
        assert!(matches!(&sent[1], InvokeResponseBody::Raw(raw) if raw == b"ab"));
    }

    fn flood(
        app: &Arc<tokio::sync::Semaphore>,
        frames: u64,
    ) -> (Arc<Window>, Arc<Mutex<usize>>, tokio::task::JoinHandle<()>) {
        const RUN: usize = 64 * 1024;
        let (tx, rx) = mpsc::channel(frames as usize);
        for n in 0..frames {
            let chunk = rpc::output_frame::Chunk {
                handle: 1,
                offset: n * RUN as u64,
                bytes: vec![b'y'; RUN],
            };
            let _ = tx.try_send(BinaryFrame::Bytes(chunk));
        }
        let window = Arc::new(Window::new(Arc::clone(app)));
        let sent = Arc::new(Mutex::new(0));
        let (relayed, counted) = (Arc::clone(&window), Arc::clone(&sent));
        let task = tokio::spawn(async move {
            let _open = tx;
            relay(rx, 1, 0, &relayed, |body| {
                if let InvokeResponseBody::Raw(raw) = body {
                    *counted.lock().unpoisoned() += raw.len();
                }
                true
            })
            .await;
        });
        (window, sent, task)
    }

    async fn settled() {
        for _ in 0..50 {
            tokio::task::yield_now().await;
        }
    }

    #[tokio::test]
    async fn x14_app_relay_holds_at_most_a_window_unconsumed() {
        use crate::output_window::{APP_BYTES, TERMINAL_BYTES, app_window};
        const RUN: usize = 64 * 1024;
        let app = app_window();
        let (first, first_sent, first_task) = flood(&app, 100);
        settled().await;
        assert_eq!(*first_sent.lock().unpoisoned(), TERMINAL_BYTES);
        first.consumed(4 * RUN as u64);
        settled().await;
        assert_eq!(*first_sent.lock().unpoisoned(), TERMINAL_BYTES + 4 * RUN);
        let others: Vec<_> = (0..7).map(|_| flood(&app, 100)).collect();
        settled().await;
        let (_ninth, ninth_sent, _ninth_task) = flood(&app, 100);
        settled().await;
        let total = *first_sent.lock().unpoisoned()
            + others
                .iter()
                .map(|(_, sent, _)| *sent.lock().unpoisoned())
                .sum::<usize>();
        assert_eq!(total - 4 * RUN, APP_BYTES);
        assert_eq!(*ninth_sent.lock().unpoisoned(), 0);
        first_task.abort();
        drop(first);
        settled().await;
        assert_eq!(*ninth_sent.lock().unpoisoned(), TERMINAL_BYTES);
    }
}
