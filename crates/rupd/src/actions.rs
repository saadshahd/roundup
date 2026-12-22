//! NA6–NA9: `action.list` and `action.run` are relayed live to the App that registered with
//! `action.serve`. The Daemon holds no action list of its own.

use parking_lot::Mutex;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use contracts::action::{ActionRow, RunParams};
use contracts::{ActorKind, Verb};
use rpc::{RpcError, code};
use serde_json::{Value, json};
use tokio::sync::{mpsc, oneshot};

use crate::connection::Frame;
use crate::{Conn, Daemon};

/// NA9: how long the Daemon waits for the App's answer.
const CALL_TIMEOUT: Duration = Duration::from_secs(10);

type Pending = HashMap<u64, oneshot::Sender<Result<Value, RpcError>>>;

struct App {
    frames: mpsc::UnboundedSender<Frame>,
    /// The App's process, whose own connections keep LK1's `other-project` answer (LK6).
    peer: Option<u32>,
    pending: Pending,
}

/// The one registered answerer. Dropping it drops its pending senders, which ends those calls as lost.
#[derive(Default)]
pub(crate) struct Answerer {
    app: Mutex<Option<App>>,
    next: AtomicU64,
    timeout: Option<Duration>,
}

enum Relay {
    NoApp,
    Lost,
    Answer(Result<Value, RpcError>),
}

impl Answerer {
    #[cfg(test)]
    pub(crate) fn with_timeout(timeout: Duration) -> Self {
        Self {
            timeout: Some(timeout),
            ..Self::default()
        }
    }

    /// A second registration replaces the first (NA6 policy).
    fn register(&self, frames: mpsc::UnboundedSender<Frame>, peer: Option<u32>) {
        let previous = self.app.lock().replace(App {
            frames,
            peer,
            pending: Pending::new(),
        });
        if let Some(previous) = previous {
            // A closed old connection has no live confirmation left to invalidate.
            let _ = previous
                .frames
                .send(json!({"jsonrpc":"2.0", "method":"action.closed"}).into());
        }
    }

    /// Whether `peer` is the process of the registered App.
    pub(crate) fn is_app(&self, peer: Option<u32>) -> bool {
        peer.is_some() && self.app.lock().as_ref().is_some_and(|app| app.peer == peer)
    }

    /// The App's connection closed: its registration ends and its pending calls are lost.
    pub(crate) fn closed(&self, frames: &mpsc::UnboundedSender<Frame>) {
        let mut app = self.app.lock();
        if app
            .as_ref()
            .is_some_and(|app| app.frames.same_channel(frames))
        {
            *app = None;
        }
    }

    /// An answer line from `frames`' connection; one from any other connection is ignored.
    pub(crate) fn answer(&self, frames: &mpsc::UnboundedSender<Frame>, line: &Value) {
        let Some(id) = line["id"].as_u64() else {
            return;
        };
        let mut app = self.app.lock();
        let Some(app) = app.as_mut().filter(|app| app.frames.same_channel(frames)) else {
            return;
        };
        let Some(waiting) = app.pending.remove(&id) else {
            return;
        };
        let answer = match line.get("error") {
            Some(error) => Err(serde_json::from_value(error.clone())
                .unwrap_or_else(|_| RpcError::internal("the App's refusal was malformed"))),
            None => Ok(line.get("result").cloned().unwrap_or(Value::Null)),
        };
        let _ = waiting.send(answer);
    }

    async fn relay(&self, method: &str, params: Value) -> Relay {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = oneshot::channel();
        {
            let mut app = self.app.lock();
            let Some(app) = app.as_mut() else {
                return Relay::NoApp;
            };
            let request = json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params });
            if app.frames.send(request.into()).is_err() {
                return Relay::NoApp;
            }
            app.pending.insert(id, tx);
        }
        let answer = if method.starts_with("project.") {
            // Consent has no clock deadline; losing the registered connection ends the wait.
            rx.await.ok()
        } else {
            tokio::time::timeout(self.timeout.unwrap_or(CALL_TIMEOUT), rx)
                .await
                .ok()
                .and_then(Result::ok)
        };
        match answer {
            Some(answer) => Relay::Answer(answer),
            _ => {
                if let Some(app) = self.app.lock().as_mut() {
                    app.pending.remove(&id);
                }
                Relay::Lost
            }
        }
    }
}

fn app_closed() -> RpcError {
    RpcError::new(
        code::APP_CLOSED,
        "the roundup App is not open; open it and retry",
    )
}

fn invalid(message: String) -> RpcError {
    RpcError::new(code::INVALID_PARAMS, message)
}

/// `action.list` rows as the App answered them, followed by the User actions: the declared
/// `Vec<ActionRow>` on the wire, with an optional App arg still carrying no `required` key.
#[derive(serde::Serialize)]
#[serde(transparent)]
pub(super) struct ListedRows(Value);

impl rpc::Declared<Vec<ActionRow>> for ListedRows {}

impl Daemon {
    /// Validate the folder, relay `method` to the App and answer what the App answered, with the
    /// folder as resolved here.
    async fn project_relay(
        &self,
        conn: &Conn,
        method: &str,
        path: &str,
        machine: Option<&str>,
        fields: Option<Value>,
    ) -> Result<(String, Value), RpcError> {
        let folder = std::path::Path::new(path);
        if !folder.is_absolute() {
            return Err(invalid(format!("path {path} is not absolute")));
        }
        let path = match machine {
            Some(machine) => self.remote_folder(machine, path).await?,
            None => {
                if !folder.is_dir() {
                    return Err(RpcError::not_found(format!("directory {path}")));
                }
                folder
                    .canonicalize()
                    .map_err(RpcError::internal)?
                    .to_string_lossy()
                    .into_owned()
            }
        };
        let agent = match conn.actor.kind {
            ActorKind::Agent => {
                let nodes = self.rail().await?;
                let node = nodes
                    .iter()
                    .find(|node| {
                        node.id == conn.actor.id
                            && matches!(
                                node.kind(),
                                contracts::agent::NodeKind::Agent
                                    | contracts::agent::NodeKind::Workstream
                            )
                    })
                    .ok_or_else(|| {
                        RpcError::forbidden("Project opening requires an existing Agent or Door")
                    })?;
                Some(json!({"id": node.id, "name": node.name}))
            }
            ActorKind::User if fields.is_none() => None,
            ActorKind::User => {
                return Err(RpcError::forbidden(
                    "this Project call requires an existing Agent or Door",
                ));
            }
            ActorKind::Ext | ActorKind::Guest => {
                return Err(RpcError::forbidden(
                    "only the user or an existing Agent opens a Project",
                ));
            }
        };
        let mut request = json!({"path": path, "source": self.project, "agent": agent});
        if let (Some(machine), Some(object)) = (machine, request.as_object_mut()) {
            object.insert("machine".to_owned(), json!(machine));
        }
        if let (Some(Value::Object(fields)), Some(object)) = (fields, request.as_object_mut()) {
            object.extend(fields);
        }
        match self.actions.relay(method, request).await {
            Relay::NoApp => Err(app_closed()),
            Relay::Lost => Err(RpcError::new(
                code::UNKNOWN_OUTCOME,
                format!(
                    "the App connection was lost while opening {path}; inspect open Projects before retrying"
                ),
            )),
            Relay::Answer(answer) => Ok((path, answer?)),
        }
    }

    /// MC30: the folder's canonical path on `machine`, which `machine.list` must name; the folder
    /// is read where it is, through herdr-core's exec.
    async fn remote_folder(&self, machine: &str, path: &str) -> Result<String, RpcError> {
        let listed = self.terminals.machine_names().await?;
        if !listed.iter().any(|name| name == machine) {
            return Err(invalid(format!(
                "unknown_machine: {machine} is not in the Machine list"
            )));
        }
        let command = ["sh", "-c", "cd \"$1\" && pwd -P", "sh", path].map(str::to_owned);
        let ran = self
            .terminals
            .exec(machine, &command, "/", std::time::Duration::from_secs(15))
            .await?;
        if ran.code != Some(0) {
            return Err(RpcError::not_found(format!(
                "directory {path} on {machine}"
            )));
        }
        Ok(String::from_utf8_lossy(&ran.stdout).trim().to_owned())
    }

    pub(super) async fn project_open(
        &self,
        conn: &mut Conn,
        p: contracts::project::OpenParams,
    ) -> Result<contracts::project::Opened, RpcError> {
        let (path, value) = self
            .project_relay(conn, "project.open", &p.path, p.machine.as_deref(), None)
            .await?;
        let opened: contracts::project::Opened =
            serde_json::from_value(value).map_err(RpcError::internal)?;
        if opened.path != path {
            return Err(RpcError::new(
                code::UNKNOWN_OUTCOME,
                "the App answered with a different Project; inspect open Projects before retrying",
            ));
        }
        self.ctx(conn.actor.clone())
            .touch(Verb::Wrote, &format!("project:{}", opened.path))?;
        Ok(opened)
    }

    pub(super) async fn project_start(
        &self,
        conn: &mut Conn,
        mut start: contracts::project::StartParams,
    ) -> Result<contracts::project::StartedRow, RpcError> {
        start.name = agents::agent_name(&start.name).map_err(invalid)?;
        if start.prompt.trim().is_empty() {
            return Err(invalid("start requires a nonblank prompt".into()));
        }
        if start.kind == contracts::project::StartKind::Mode
            && start.prompt.chars().count() > contracts::agent::MODE_PROMPT_MAX
        {
            return Err(invalid("the Mode prompt is too long".into()));
        }
        let (path, value) = self
            .project_relay(
                conn,
                "project.start",
                &start.path,
                None,
                Some(json!({"kind": start.kind, "name": start.name, "prompt": start.prompt})),
            )
            .await?;
        let started: contracts::project::StartedRow =
            serde_json::from_value(value).map_err(RpcError::internal)?;
        if started.path != path || started.kind != start.kind || started.id.is_empty() {
            return Err(RpcError::unknown_outcome(
                "the App answered with a different Project or start kind; inspect the target before retrying",
            ));
        }
        self.ctx(conn.actor.clone())
            .touch(Verb::Wrote, &format!("project:{}", started.path))?;
        Ok(started)
    }

    /// X9480a: a Todo call at another Project goes to the App, which makes it on that Project's
    /// own connection; nothing starts there. `done` is what the App must have answered.
    async fn project_todo(
        &self,
        conn: &Conn,
        method: &str,
        path: &str,
        fields: Value,
    ) -> Result<contracts::todo::Todo, RpcError> {
        let (path, value) = self
            .project_relay(conn, method, path, None, Some(fields))
            .await?;
        let todo: contracts::todo::Todo =
            serde_json::from_value(value).map_err(RpcError::internal)?;
        self.ctx(conn.actor.clone())
            .touch(Verb::Wrote, &format!("project:{path}"))?;
        Ok(todo)
    }

    pub(super) async fn project_todo_update(
        &self,
        conn: &mut Conn,
        p: contracts::project::TodoUpdateParams,
    ) -> Result<contracts::todo::Todo, RpcError> {
        let fields = json!({"id": p.id, "title": p.title, "body": p.body});
        self.project_todo(conn, "project.todoUpdate", &p.path, fields)
            .await
    }

    pub(super) async fn project_todo_assign(
        &self,
        conn: &mut Conn,
        p: contracts::project::TodoAssignParams,
    ) -> Result<contracts::todo::Todo, RpcError> {
        let fields = json!({"id": p.id, "owner": p.owner});
        self.project_todo(conn, "project.todoAssign", &p.path, fields)
            .await
    }

    pub(super) async fn action_serve(&self, conn: &mut Conn) -> Result<(), RpcError> {
        if conn.actor.kind != ActorKind::User {
            return Err(RpcError::forbidden("only the user's App answers actions"));
        }
        self.actions.register(conn.events.clone(), conn.peer);
        // UA3: the names the App now holds are checked against the User actions.
        self.extensions.app_registered();
        Ok(())
    }

    pub(super) async fn action_user_list(
        &self,
        conn: &mut Conn,
    ) -> Result<Vec<ActionRow>, RpcError> {
        self.ctx(conn.actor.clone())
            .touch(Verb::Read, "action:userList")?;
        Ok(self.extensions.rows())
    }

    /// EP5: behind `Gate::Attested`; the Extension reloads to be told what it is now granted.
    pub(super) async fn extension_approve(
        &self,
        conn: &mut Conn,
        p: contracts::extension::ApproveParams,
    ) -> Result<(), RpcError> {
        self.ctx(conn.actor.clone())
            .touch(Verb::Wrote, &format!("extension:{}", p.dir))?;
        self.extensions.approve(p)
    }

    pub(super) async fn extension_settings(
        &self,
        conn: &mut Conn,
        p: contracts::extension::SettingsRead,
    ) -> Result<contracts::extension::ExtensionSettings, RpcError> {
        self.ctx(conn.actor.clone())
            .touch(Verb::Read, &format!("extension:{}", p.dir))?;
        self.extensions.settings(self, &p.dir)
    }

    /// HU9: behind `Gate::Attested`, so only the App's connection sets a value.
    pub(super) async fn extension_set_setting(
        &self,
        conn: &mut Conn,
        p: contracts::extension::SetSettingParams,
    ) -> Result<(), RpcError> {
        self.ctx(conn.actor.clone())
            .touch(Verb::Wrote, &format!("extension:{}", p.dir))?;
        let _ = self.extensions.save_setting(self, p)?.await;
        Ok(())
    }

    pub(super) async fn extension_set_secret(
        &self,
        conn: &mut Conn,
        p: contracts::extension_install::SetSecretParams,
    ) -> Result<(), RpcError> {
        self.ctx(conn.actor.clone())
            .touch(Verb::Wrote, &format!("extension:{}", p.dir))?;
        let _ = self.extensions.set_secret(&p)?.await;
        Ok(())
    }

    pub(super) async fn extension_remove(
        &self,
        conn: &mut Conn,
        p: contracts::extension_install::RemoveParams,
    ) -> Result<(), RpcError> {
        self.ctx(conn.actor.clone())
            .touch(Verb::Wrote, &format!("extension:{}", p.dir))?;
        let _ = self.extensions.remove(&p)?.await;
        Ok(())
    }

    pub(super) async fn extension_stage(
        &self,
        conn: &mut Conn,
        p: contracts::extension_install::StageParams,
    ) -> Result<contracts::extension_install::Staged, RpcError> {
        self.ctx(conn.actor.clone())
            .touch(Verb::Wrote, "extension:staging")?;
        self.extensions.stage(p).await
    }

    pub(super) async fn extension_install(
        &self,
        conn: &mut Conn,
        p: contracts::extension_install::CommitParams,
    ) -> Result<contracts::extension_install::ExtensionRow, RpcError> {
        self.ctx(conn.actor.clone())
            .touch(Verb::Wrote, "extension:install")?;
        let (row, scan) = self.extensions.install(&p)?;
        let _ = scan.await;
        Ok(row)
    }

    pub(super) async fn extension_update(
        &self,
        conn: &mut Conn,
        p: contracts::extension_install::CommitParams,
    ) -> Result<contracts::extension_install::ExtensionRow, RpcError> {
        self.ctx(conn.actor.clone())
            .touch(Verb::Wrote, "extension:update")?;
        let (row, scan) = self.extensions.update(&p)?;
        let _ = scan.await;
        Ok(row)
    }

    pub(super) async fn extension_available(
        &self,
        conn: &mut Conn,
    ) -> Result<Vec<contracts::extension_install::AvailableExtension>, RpcError> {
        self.ctx(conn.actor.clone())
            .touch(Verb::Read, "extension:available")?;
        Ok(self.extensions.available())
    }

    pub(super) async fn extension_list(
        &self,
        conn: &mut Conn,
    ) -> Result<Vec<contracts::extension_install::ExtensionRow>, RpcError> {
        self.ctx(conn.actor.clone())
            .touch(Verb::Read, "extension:list")?;
        Ok(self.extensions.list(self))
    }

    /// HU9: behind `Gate::Attested`, like `extension.approve`.
    pub(super) async fn extension_set_on(
        &self,
        conn: &mut Conn,
        p: contracts::extension::SetOnParams,
    ) -> Result<contracts::extension::SetOnResult, RpcError> {
        self.ctx(conn.actor.clone())
            .touch(Verb::Wrote, &format!("extension:{}", p.dir))?;
        let loading = self.extensions.set_on(&p)?;
        let _ = loading.await;
        Ok(self.extensions.waiting(&p.dir))
    }

    /// EP14: behind `Gate::Attested`, like the Start and Stop beside it.
    pub(super) async fn extension_restart(
        &self,
        conn: &mut Conn,
        p: contracts::extension::SupervisionParams,
    ) -> Result<(), RpcError> {
        self.ctx(conn.actor.clone())
            .touch(Verb::Wrote, &format!("extension:{}", p.dir))?;
        self.extensions.restart(&p.dir).await
    }

    pub(super) async fn extension_start(
        &self,
        conn: &mut Conn,
        p: contracts::extension::SupervisionParams,
    ) -> Result<(), RpcError> {
        self.ctx(conn.actor.clone())
            .touch(Verb::Wrote, &format!("extension:{}", p.dir))?;
        self.extensions.start_stopped(&p.dir).await
    }

    pub(super) async fn extension_stop(
        &self,
        conn: &mut Conn,
        p: contracts::extension::SupervisionParams,
    ) -> Result<(), RpcError> {
        self.ctx(conn.actor.clone())
            .touch(Verb::Wrote, &format!("extension:{}", p.dir))?;
        self.extensions.stop_stopped(&p.dir).await
    }

    /// EP9: behind `Gate::Attested`, so only the App's connection presses a button.
    pub(super) async fn panel_click(
        &self,
        conn: &mut Conn,
        p: contracts::extension::PanelClick,
    ) -> Result<(), RpcError> {
        self.ctx(conn.actor.clone())
            .touch(Verb::Wrote, &format!("panel:{}", p.render))?;
        self.extensions.click(p).await
    }

    pub(super) async fn panel_read(
        &self,
        conn: &mut Conn,
        p: contracts::extension::PanelRead,
    ) -> Result<contracts::extension::CurrentPanel, RpcError> {
        self.ctx(conn.actor.clone())
            .touch(Verb::Read, &format!("panel:{}", p.dir))?;
        Ok(self.extensions.panel(&p.dir))
    }

    pub(super) async fn extension_capabilities(
        &self,
        conn: &mut Conn,
    ) -> Result<Vec<contracts::extension::ExtensionCapabilities>, RpcError> {
        self.ctx(conn.actor.clone())
            .touch(Verb::Read, "extension:capabilities")?;
        Ok(self.extensions.capabilities())
    }

    pub(super) async fn config_read(
        &self,
        conn: &mut Conn,
    ) -> Result<contracts::config::ConfigState, RpcError> {
        self.ctx(conn.actor.clone())
            .touch(Verb::Read, "config:read")?;
        Ok(self.config.state())
    }

    pub(super) async fn action_list(&self, conn: &mut Conn) -> Result<ListedRows, RpcError> {
        let mut rows = self.app_list().await?;
        self.ctx(conn.actor.clone())
            .touch(Verb::Read, "action:list")?;
        // UA1: the User actions follow the App's rows, which stay as the App answered them.
        if let Some(app) = rows.as_array_mut() {
            let names = app
                .iter()
                .filter_map(|row| row["name"].as_str().map(str::to_owned));
            self.extensions.built_in(self, names.collect());
            app.extend(self.extensions.rows().iter().map(|row| json!(row)));
        }
        Ok(ListedRows(rows))
    }

    pub(super) async fn action_run(
        &self,
        conn: &mut Conn,
        run: RunParams,
    ) -> Result<contracts::action::RunResult, RpcError> {
        let ctx = self.ctx(conn.actor.clone());
        // HU61: an Extension's own `rup` command is the one action an Agent runs too.
        if conn.actor.kind != ActorKind::User && !self.extensions.is_command(&run.name) {
            return Err(RpcError::forbidden(
                "only the user runs an action; typing and keys stay the user's",
            ));
        }
        // UA5: a User action runs in the host and does not need the App.
        if let Some(result) = self.extensions.run(self, &run, &conn.actor).await {
            return serde_json::from_value(result?).map_err(RpcError::internal);
        }
        // Decode-only: the rows are read here, never re-encoded.
        let rows: Vec<ActionRow> =
            serde_json::from_value(self.app_list().await?).map_err(RpcError::internal)?;
        let row = rows
            .iter()
            .find(|row| row.name == run.name)
            .ok_or_else(|| {
                invalid(format!(
                    "unknown action \"{}\"; run \"rup actions\"",
                    run.name
                ))
            })?;
        if let Some(pair) = run
            .args
            .iter()
            .find(|pair| !row.args.iter().any(|arg| arg.key == pair.key))
        {
            let known: Vec<_> = row.args.iter().map(|arg| arg.key.as_str()).collect();
            return Err(invalid(format!(
                "unknown argument \"{}\" for {}; its arguments: {}",
                pair.key,
                run.name,
                if known.is_empty() {
                    "none".into()
                } else {
                    known.join(", ")
                }
            )));
        }
        ctx.touch(Verb::Wrote, &format!("action:{}", run.name))?;
        for pair in &run.args {
            ctx.touch(Verb::Wrote, &format!("action:{}:{}", run.name, pair.key))?;
        }
        match self.actions.relay("action.run", json!(run)).await {
            Relay::NoApp => Err(app_closed()),
            Relay::Lost => Err(RpcError::new(
                code::UNKNOWN_OUTCOME,
                format!("the App did not answer; \"{}\" may have run", run.name),
            )),
            Relay::Answer(answer) => serde_json::from_value(answer?).map_err(RpcError::internal),
        }
    }

    /// LK6: the one typed read the relay carries, answered by the Daemon of the link's Project.
    pub(crate) async fn relay_link_read(&self, url: &str) -> Result<Value, RpcError> {
        match self.actions.relay("link.read", json!({ "url": url })).await {
            Relay::NoApp => Err(app_closed()),
            Relay::Lost => Err(RpcError::new(
                code::UNKNOWN_OUTCOME,
                "the App did not answer the link read; retry it",
            )),
            Relay::Answer(answer) => answer,
        }
    }

    /// The App's own list, as it answered.
    pub(crate) async fn app_list(&self) -> Result<Value, RpcError> {
        match self.actions.relay("action.list", Value::Null).await {
            Relay::NoApp | Relay::Lost => Err(app_closed()),
            Relay::Answer(answer) => answer,
        }
    }
}
