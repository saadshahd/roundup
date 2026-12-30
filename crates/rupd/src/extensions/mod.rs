mod action_rows;
mod approvals;
mod asks;
mod bundle;
pub use bundle::touched;
mod child;
mod ci;
mod ci_rail;
mod ci_send;
mod commands;
pub(crate) mod decide;
mod github;
mod grants;
mod idle_gate;
mod install;
#[cfg(target_os = "macos")]
mod keychain;
mod lease;
mod manage;
mod manifest;
mod node;
mod panels;
mod parts;
mod record;
mod scope;
mod secrets;
mod settings;
mod skills;
mod store;
pub(crate) mod supervise;
#[cfg(test)]
mod tests;
mod todo_frame;

use crate::field::Field;
use parking_lot::Mutex;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Weak};
use std::time::Duration;

use contracts::action::{ActionRow, ExtensionProblem, RunParams};
use contracts::extension::{Capability, StopReason};
use contracts::{Actor, EventData};
use rpc::{RpcError, code};
use serde_json::{Value, json};
use tokio::sync::mpsc;

use crate::Daemon;
use action_rows::{check_args, declared_rows};
use approvals::Approvals;
use child::{Child, Ended, Exit, Started};
use manifest::Manifest;
use panels::Renders;
use supervise::Supervision;

const CALL_TIMEOUT: Duration = Duration::from_secs(10);
const SETTLE: Duration = Duration::from_millis(150);

const NODE_MISSING: &str =
    "node was not found on the PATH; install Node.js (https://nodejs.org) and restart roundup";

pub(crate) struct Host {
    dir: PathBuf,
    node: OsString,
    timeout: Duration,
    started: AtomicBool,
    state: Mutex<State>,
    approvals: Approvals,
    app: scope::AppWide,
    bundled: Option<PathBuf>,
    store: Mutex<Option<store::Store>>,
    secrets: Arc<dyn secrets::SecretStore>,
    renders: Mutex<Option<Renders>>,
    clicks: AtomicU64,
    placements: Mutex<HashMap<String, String>>,
    placed_file: Option<PathBuf>,
    groups: Mutex<HashMap<String, node::Grouped>>,
    groups_file: Option<PathBuf>,
    names: Mutex<HashMap<String, Vec<String>>>,
    names_file: Option<PathBuf>,
    heard_file: Option<PathBuf>,
    todo_agents: Mutex<Vec<(u32, String, String)>>,
    heard_agents: Mutex<HashMap<String, String>>,
    idled: Mutex<std::collections::HashSet<String>>,
    waited: Mutex<std::collections::HashSet<String>>,
    settling: Mutex<std::collections::HashMap<String, u64>>,
    settles: std::sync::atomic::AtomicU64,
    waiting: Mutex<std::collections::HashSet<String>>,
    stalled: Mutex<std::collections::HashMap<String, contracts::extension::StallCause>>,
    unheard: Mutex<Vec<(String, contracts::extension::ToExtension)>>,
    daemon: Mutex<Weak<Daemon>>,
    scanning: tokio::sync::Mutex<()>,
    publishing: Mutex<()>,
}

#[derive(Default)]
struct State {
    loaded: BTreeMap<String, Loaded>,
    built_in: Option<HashSet<String>>,
    reported: HashSet<(String, String, &'static str)>,
    listed: Vec<(ActionRow, String)>,
    supervised: HashMap<String, Supervision>,
    unclaimed_answers: HashMap<String, contracts::extension::LastAnswer>,
}

struct Loaded {
    fingerprint: String,
    name: String,
    uses: Vec<Capability>,
    granted: Vec<Capability>,
    declared: Vec<ActionRow>,
    live: Option<Arc<Child>>,
    shown: Option<panels::Shown>,
    health: Option<String>,
    settings: Vec<contracts::extension::SettingDecl>,
    last_answer: contracts::extension::LastAnswer,
    description: Option<String>,
    off: bool,
    toggles: agents::claude_code::Toggles,
    bundled: bool,
}

impl Host {
    pub(crate) fn new(dir: PathBuf) -> Self {
        let beside = |name: &str| {
            dir.parent()
                .filter(|parent| !parent.as_os_str().is_empty())
                .map(|parent| parent.join(name))
        };
        let placed_file = beside("extension-placements.json");
        let heard_file = beside("extension-heard.json");
        let groups_file = beside("extension-groups.json");
        let names_file = beside("extension-group-names.json");
        let heard: todo_frame::Heard = heard_file.as_deref().map(record::read).unwrap_or_default();
        Self {
            approvals: Approvals::load(beside("extension-approvals.json")),
            app: scope::AppWide::load(beside("extension-app-settings.json")),
            dir,
            bundled: None,
            secrets: secrets::system(),
            node: "node".into(),
            timeout: CALL_TIMEOUT,
            started: AtomicBool::new(false),
            state: Mutex::default(),
            store: Mutex::new(None),
            renders: Mutex::new(None),
            clicks: AtomicU64::new(0),
            placements: Mutex::new(placed_file.as_deref().map(record::read).unwrap_or_default()),
            placed_file,
            groups: Mutex::new(groups_file.as_deref().map(record::read).unwrap_or_default()),
            groups_file,
            names: Mutex::new(names_file.as_deref().map(record::read).unwrap_or_default()),
            names_file,
            heard_file,
            todo_agents: Mutex::new(heard.todos),
            heard_agents: Mutex::new(heard.agents),
            idled: Mutex::new(heard.idled),
            waited: Mutex::default(),
            settling: Mutex::default(),
            settles: std::sync::atomic::AtomicU64::new(0),
            waiting: Mutex::default(),
            stalled: Mutex::default(),
            unheard: Mutex::new(heard.ends),
            daemon: Mutex::new(Weak::new()),
            scanning: tokio::sync::Mutex::new(()),
            publishing: Mutex::new(()),
        }
    }

    #[cfg(test)]
    pub(crate) fn for_test(dir: PathBuf, node: &str, timeout: Duration) -> Self {
        Self {
            node: node.into(),
            timeout,
            secrets: Arc::new(secrets::Memory::default()),
            ..Self::new(dir)
        }
    }

    pub(crate) fn start(&self, daemon: &Arc<Daemon>) {
        if self.started.swap(true, Ordering::SeqCst) {
            return;
        }
        *self.daemon.lock() = Arc::downgrade(daemon);
        daemon
            .ask_extensions
            .bind(Arc::new(asks::Modes(Arc::downgrade(daemon))));
        daemon
            .agents
            .ci_stop_slot()
            .bind(Arc::new(ci_rail::Stops(Arc::downgrade(daemon))));
        daemon
            .agents
            .decide_slot()
            .bind(Arc::new(decide::Decides(Arc::downgrade(daemon))));
        skills::bind(daemon);
        match Renders::open(&daemon.data_dir.join("project.db")) {
            Ok(renders) => *self.renders.lock() = Some(renders),
            Err(err) => log::warn!("panel render counter not opened, panels refused: {err}"),
        }
        match store::Store::open(&daemon.data_dir.join("project.db")) {
            Ok(opened) => {
                match opened.answers() {
                    Ok(answers) => self.state.lock().unclaimed_answers = answers,
                    Err(err) => log::warn!("extension answers not read: {err}"),
                }
                *self.store.lock() = Some(opened);
            }
            Err(err) => log::warn!("extension store not opened, $.store.set refused: {err}"),
        }
        Self::run_leases(Arc::clone(daemon));
        Self::run_owed_ci(Arc::clone(daemon));
        let stalls = Arc::downgrade(daemon);
        daemon.agents.observe_stall(Arc::new(move |agent, cause| {
            let (stalls, agent) = (stalls.clone(), agent.to_owned());
            tokio::spawn(async move {
                if let Some(daemon) = stalls.upgrade() {
                    daemon.extensions.tell_stalled(&agent, cause).await;
                }
            });
        }));
        tokio::spawn(todo_frame::hear_agents_end(
            daemon.bus.subscribe(),
            Arc::downgrade(daemon),
        ));
        let daemon = Arc::clone(daemon);
        tokio::spawn(async move {
            let host = &daemon.extensions;
            let (changes, mut changed) = mpsc::unbounded_channel();
            let _watcher = host.watch(changes.clone());
            let _app_watcher = host.watch_app_wide(&daemon, changes);
            host.scan(&daemon).await;
            host.hear_again(&daemon).await;
            while let Some(mut touched) = changed.recv().await {
                while let Ok(Some(more)) = tokio::time::timeout(SETTLE, changed.recv()).await {
                    touched.extend(more);
                }
                host.scan_named(&daemon, &touched).await;
            }
        });
    }

    fn watch(
        &self,
        changes: mpsc::UnboundedSender<BTreeSet<String>>,
    ) -> agents::file_stream::Handle {
        let dir = self.dir.clone();
        agents::file_stream::shared().register(
            &self.dir,
            agents::file_stream::Scope::Tree,
            move |change| {
                let _ = changes.send(touched(&dir, std::slice::from_ref(&change.path)));
            },
        )
    }

    async fn scan(&self, daemon: &Arc<Daemon>) {
        self.scan_of(daemon, None).await;
    }

    pub(crate) async fn scan_named(&self, daemon: &Arc<Daemon>, names: &BTreeSet<String>) {
        if !names.is_empty() {
            self.scan_of(daemon, Some(names)).await;
        }
    }

    async fn scan_of(&self, daemon: &Arc<Daemon>, only: Option<&BTreeSet<String>>) {
        let _one = self.scanning.lock().await;
        let folders = only.map_or_else(|| self.discover(), |names| self.discover_named(names));
        let gone: Vec<String> = {
            let state = self.state.lock();
            state
                .loaded
                .keys()
                .filter(|folder| only.is_none_or(|names| names.contains(*folder)))
                .filter(|folder| !folders.contains_key(*folder))
                .cloned()
                .collect()
        };
        let mut removed = false;
        for folder in gone {
            let old = {
                let mut state = self.state.lock();
                state.supervised.remove(&folder);
                state.loaded.remove(&folder)
            };
            if let Some(old) = old {
                if let Some(child) = old.live {
                    child.stop();
                }
                self.state
                    .lock()
                    .reported
                    .retain(|(name, ..)| *name != old.name);
                if let Some(kept) = &*self.store.lock()
                    && let Err(err) = kept.forget(&folder)
                {
                    log::warn!("extension store not deleted: {err}");
                }
                removed = true;
            }
        }
        if removed {
            self.reconcile(daemon, true);
        }
        let mut loads = tokio::task::JoinSet::new();
        for (name, (folder, print)) in folders {
            let known = self.state.lock().loaded.get(&name).map(|loaded| {
                (
                    loaded.fingerprint == print,
                    loaded.name.clone(),
                    loaded.uses.clone(),
                    loaded.granted.clone(),
                )
            });
            let unchanged = known.is_some_and(|(same, loaded_name, uses, granted)| {
                same && self.granted(&name, &loaded_name, &uses) == granted
            });
            if !unchanged {
                let daemon = Arc::clone(daemon);
                loads.spawn(
                    async move { daemon.extensions.load(&daemon, name, folder, print).await },
                );
            }
        }
        while loads.join_next().await.is_some() {}
        self.publish(daemon);
    }

    fn problem(&self, daemon: &Daemon, extension: &str, cause: String) {
        daemon.bus.emit(
            Actor::daemon(),
            EventData::ExtensionProblem(ExtensionProblem {
                extension: extension.into(),
                cause,
            }),
        );
    }

    async fn load(
        &self,
        daemon: &Arc<Daemon>,
        folder_name: String,
        folder: PathBuf,
        print: String,
    ) {
        let (folder, manifest) = match manifest::read(&folder) {
            Ok((folder, mut manifest)) => {
                manifest.dir.clone_from(&folder_name);
                manifest.granted = self.granted(&folder_name, &manifest.name, &manifest.uses);
                (folder, Arc::new(manifest))
            }
            Err(cause) => {
                self.problem(daemon, &folder_name, cause);
                self.remember(&folder_name, print, None);
                return;
            }
        };
        let name = manifest.name.clone();
        if self.stay_off(daemon, &folder_name, &print, &manifest).await {
            return;
        }
        let service = manifest.granted.contains(&Capability::Service);
        if service {
            self.begin(&folder_name);
            daemon.bus.emit(Actor::daemon(), EventData::RailChanged);
            if let Some(old) = self.take_live(daemon, &folder_name) {
                old.end(StopReason::Reload).await;
            }
        }
        let outcome = self
            .register(daemon, &folder_name, &folder, &manifest)
            .await;
        let (started, (declared, causes)) = match outcome {
            Ok(registered) => registered,
            Err(cause) if service => {
                self.remember(&folder_name, print, Some(&manifest));
                self.refuse(daemon, &folder_name, cause);
                daemon.bus.emit(Actor::daemon(), EventData::RailChanged);
                return;
            }
            Err(cause) => {
                self.problem(daemon, &name, cause);
                self.remember(&folder_name, print, None);
                return;
            }
        };
        let child = Arc::clone(&started.child);
        let bundled = self.ships(&folder_name);
        let old = {
            let mut state = self.state.lock();
            state.reported.retain(|(ext, ..)| *ext != name);
            let last_answer = state.unclaimed_answers.remove(&folder_name);
            state.loaded.insert(
                folder_name.clone(),
                Loaded {
                    fingerprint: print,
                    name: name.clone(),
                    uses: manifest.uses.clone(),
                    granted: manifest.granted.clone(),
                    declared: declared.clone(),
                    live: Some(Arc::clone(&child)),
                    shown: None,
                    health: None,
                    settings: manifest.settings.clone(),
                    last_answer: last_answer.unwrap_or_default(),
                    description: manifest.description.clone(),
                    off: false,
                    toggles: agents::claude_code::Toggles::default(),
                    bundled,
                },
            )
        };
        if let Some(child) = old.and_then(|old| old.live) {
            child.stop();
        }
        self.save_answer(&folder_name);
        self.tell_unheard(&folder_name, &child).await;
        daemon
            .pr_watches
            .unhear(&daemon.todos.open_pr_todos_of(&node::node_id(&folder_name)));
        self.problems_of_declaring(daemon, &name, causes);
        self.reconcile(daemon, true);
        self.publish(daemon);
        if service {
            self.running(&folder_name);
            daemon.bus.emit(Actor::daemon(), EventData::RailChanged);
        }
        let Started { shown, ended, .. } = started;
        tokio::spawn(Self::answer_shows(
            Arc::clone(daemon),
            folder_name.clone(),
            Arc::clone(&child),
            shown,
        ));
        let daemon = Arc::clone(daemon);
        tokio::spawn(async move {
            let ended = ended.await.unwrap_or(Ended {
                in_flight: 0,
                exit: Exit::Unknown,
            });
            daemon
                .extensions
                .exited(&daemon, &folder_name, &child, ended);
        });
    }

    async fn register(
        &self,
        daemon: &Arc<Daemon>,
        name: &str,
        folder: &std::path::Path,
        manifest: &Arc<Manifest>,
    ) -> Result<(Started, (Vec<ActionRow>, Vec<String>)), String> {
        let module = folder.join(&manifest.module);
        let log = self
            .dir
            .parent()
            .map(|parent| parent.join("extension-logs").join(format!("{name}.log")));
        let started = match Child::start(
            &self.node,
            folder,
            &module,
            manifest.granted.clone(),
            log.as_deref(),
        ) {
            Ok(started) => started,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                return Err(NODE_MISSING.into());
            }
            Err(err) => return Err(format!("{}: could not start: {err}", manifest.module)),
        };
        let mut started = started;
        if let Some(calls) = started.calls.take() {
            tokio::spawn(Self::answer_calls(
                Arc::clone(daemon),
                Arc::clone(&started.child),
                Arc::clone(manifest),
                calls,
            ));
        }
        let registered = tokio::time::timeout(self.timeout, &mut started.registered).await;
        let fail = |started: &Started, cause: String| {
            started.child.stop();
            cause
        };
        match registered {
            Err(_) => Err(fail(
                &started,
                format!(
                    "{}: register did not finish within {} s and was stopped",
                    manifest.module,
                    self.timeout.as_secs_f32()
                ),
            )),
            Ok(Err(_)) => Err(format!(
                "{}: the process {} before register finished",
                manifest.module,
                started.child.exit().await
            )),
            Ok(Ok(Err(cause))) => Err(format!("{}: register failed: {cause}", manifest.module)),
            Ok(Ok(Ok(actions))) => Ok((started, commands::declared(&actions, manifest))),
        }
    }

    fn problems_of_declaring(&self, daemon: &Daemon, extension: &str, causes: Vec<String>) {
        for cause in causes {
            self.problem(daemon, extension, cause);
        }
    }

    fn exited(&self, daemon: &Arc<Daemon>, folder: &str, child: &Arc<Child>, ended: Ended) {
        let (name, service) = {
            let mut state = self.state.lock();
            let Some(loaded) = state.loaded.get_mut(folder) else {
                return;
            };
            if !loaded.live.as_ref().is_some_and(|live| live.id == child.id) {
                return;
            }
            loaded.live = None;
            loaded.shown = None;
            loaded.declared.clear();
            (loaded.name.clone(), Self::is_service(loaded))
        };
        self.publish(daemon);
        if service {
            self.after_exit(daemon, folder, ended.exit);
            daemon.bus.emit(Actor::daemon(), EventData::RailChanged);
        } else if ended.in_flight == 0 {
            self.problem(
                daemon,
                &name,
                format!(
                    "the Extension's process {}; its actions are unlisted until it reloads",
                    ended.exit
                ),
            );
        }
        self.reconcile(daemon, true);
    }

    async fn answer_calls(
        daemon: Arc<Daemon>,
        child: Arc<Child>,
        manifest: Arc<Manifest>,
        mut calls: mpsc::UnboundedReceiver<child::Call>,
    ) {
        while let Some(call) = calls.recv().await {
            let (daemon, child, manifest) = (
                Arc::clone(&daemon),
                Arc::clone(&child),
                Arc::clone(&manifest),
            );
            tokio::spawn(async move {
                let answer = daemon
                    .extensions
                    .call(&daemon, &manifest, &call.path, call.params)
                    .await;
                child.answer(call.id, answer).await;
            });
        }
    }

    async fn call(
        &self,
        daemon: &Arc<Daemon>,
        manifest: &Manifest,
        path: &str,
        params: Value,
    ) -> Result<Value, RpcError> {
        let (namespace, function) = path.split_once('.').unwrap_or((path, ""));
        if matches!(namespace, "github" | "ci") {
            return self.github_call(daemon, manifest, path, params).await;
        }
        if path == "history.read" {
            if !manifest.granted.contains(&Capability::History) {
                return Err(RpcError::forbidden(format!(
                    "{} is not granted the history capability",
                    manifest.name
                )));
            }
            return Self::dispatch_as(daemon, manifest, path, params).await;
        }
        if path == "models.choose" {
            if !manifest.permissions.iter().any(|own| own == "models") {
                return Err(RpcError::forbidden(format!(
                    "permission `models` is not declared in the manifest rup-extension.json of {}; add it to \"permissions\" to use $.{path}",
                    manifest.name
                )));
            }
            if crate::choose::wants_history(&params)
                && !manifest.granted.contains(&Capability::History)
            {
                return Err(RpcError::forbidden(format!(
                    "{} is not granted the history capability",
                    manifest.name
                )));
            }
            return Self::dispatch_as(daemon, manifest, path, params).await;
        }
        if path == "daemon.ping" {
            return Self::dispatch_as(daemon, manifest, path, params).await;
        }
        let topic = params
            .as_str()
            .or_else(|| params.get("topic").and_then(Value::as_str));
        let panel_granted = manifest.granted.contains(&Capability::Panel);
        let refused = crate::attention::refusal_for(path, panel_granted)
            .filter(|_| !manifest::notes_an_agent(path, &params))
            .or_else(|| {
                topic
                    .and_then(crate::attention::refusal)
                    .filter(|_| namespace == "bus")
            });
        if let Some(cause) = refused {
            return Err(RpcError::forbidden(format!(
                "$.{path} of {}: {cause}",
                manifest.name
            )));
        }
        if namespace == "settings" {
            return match function {
                "get" => self.settings_get(daemon, manifest),
                "set" => self.settings_set(daemon, manifest, params),
                "secret" => self.settings_secret(manifest, &params),
                _ => Err(RpcError::method_not_found(path)),
            };
        }
        let permission = manifest::permission_of(path);
        if !manifest
            .permissions
            .iter()
            .any(|declared| declared == permission)
        {
            return Err(RpcError::forbidden(format!(
                "permission `{permission}` is not declared in the manifest rup-extension.json of {}; add it to \"permissions\" to use $.{path}",
                manifest.name
            )));
        }
        match namespace {
            "clock" if function == "now" => {
                Ok(json!(u64::try_from(provenance::now_ms()).unwrap_or(0)))
            }
            "store" => self.store_call(&manifest.dir, function, params),
            "agents" | "todos" | "pads" | "project" | "models" | "rail" | "messages" => {
                let module = if namespace == "models" {
                    namespace
                } else {
                    namespace.trim_end_matches('s')
                };
                let method = format!("{module}.{function}");
                let spawns = path == "agents.spawn";
                let place = spawns && manifest.granted.contains(&Capability::AgentsPlace);
                let mut params = params;
                let mut for_todo = None;
                let mut grouped = None;
                if place {
                    Self::without_parent(&mut params);
                    for_todo = Self::without_todo(&mut params);
                    grouped = Self::without_group(&mut params);
                }
                let result = Self::dispatch_as(daemon, manifest, &method, params).await?;
                let started = result.get("id").and_then(Value::as_str);
                if let Some(id) = started.filter(|_| spawns) {
                    self.hear_end_of(id, manifest);
                }
                if let Some(id) = started.filter(|_| place) {
                    self.placed(id.to_owned(), &manifest.dir);
                    if let Some(group) = grouped {
                        self.grouped(daemon, id.to_owned(), &manifest.dir, group);
                    }
                    if let Some(todo) = for_todo {
                        self.todo_agents
                            .lock()
                            .push((todo, manifest.dir.clone(), id.to_owned()));
                        self.keep_heard();
                    }
                    daemon.bus.emit(Actor::daemon(), EventData::RailChanged);
                }
                Ok(result)
            }
            _ => Err(RpcError::method_not_found(path)),
        }
    }

    fn store_call(
        &self,
        extension: &str,
        function: &str,
        params: Value,
    ) -> Result<Value, RpcError> {
        let key = |params: &Value| {
            params["key"]
                .as_str()
                .or_else(|| params.as_str())
                .map(str::to_owned)
                .ok_or_else(|| RpcError::new(code::INVALID_PARAMS, "$.store needs a key"))
        };
        let kept = self.store.lock();
        let Some(db) = kept.as_ref() else {
            return Err(RpcError::new(
                code::INTERNAL,
                "the Project database is not open, so $.store cannot keep a key",
            ));
        };
        let failed = |err: rusqlite::Error| {
            RpcError::new(
                code::INTERNAL,
                format!("$.store could not {function}: {err}"),
            )
        };
        match function {
            "get" => Ok(db.read(extension, &key(&params)?).map_err(failed)?),
            "set" => {
                db.write(extension, &key(&params)?, params.field("value"))
                    .map_err(failed)?;
                Ok(Value::Null)
            }
            "delete" => Ok(db.take(extension, &key(&params)?).map_err(failed)?),
            _ => Err(RpcError::method_not_found(&format!("store.{function}"))),
        }
    }

    pub(crate) fn reconcile(&self, daemon: &Daemon, announce: bool) {
        let (problems, changed) = {
            let mut state = self.state.lock();
            let built_in = state.built_in.clone().unwrap_or_default();
            let mut taken: HashMap<String, String> = HashMap::new();
            let mut listed = Vec::new();
            let mut broken = Vec::new();
            for (folder, loaded) in &state.loaded {
                if loaded.live.is_none() {
                    continue;
                }
                for row in &loaded.declared {
                    let rule = if built_in.contains(&row.name) {
                        Some("built-in")
                    } else if taken
                        .get(&row.name)
                        .is_some_and(|owner| *owner != loaded.name)
                    {
                        Some("taken")
                    } else {
                        None
                    };
                    match rule {
                        Some(rule) => broken.push((loaded.name.clone(), row.name.clone(), rule)),
                        None => {
                            taken.insert(row.name.clone(), loaded.name.clone());
                            listed.push((row.clone(), folder.clone()));
                        }
                    }
                }
            }
            let problems: Vec<_> = broken
                .into_iter()
                .filter(|(extension, name, rule)| {
                    state
                        .reported
                        .insert((extension.clone(), name.clone(), rule))
                })
                .collect();
            let changed = listed != state.listed;
            state.listed = listed;
            (problems, changed)
        };
        for (extension, name, rule) in problems {
            let cause = match rule {
                "built-in" => {
                    format!("action {name}: the name is a built-in action's (rule built-in)")
                }
                _ => format!("action {name}: another Extension already declared it (rule taken)"),
            };
            self.problem(daemon, &extension, cause);
        }
        if announce || changed {
            daemon
                .bus
                .emit(Actor::daemon(), EventData::ActionUserChanged);
        }
    }

    pub(crate) fn app_registered(&self) {
        let Some(daemon) = self.daemon.lock().upgrade() else {
            return;
        };
        tokio::spawn(async move {
            if let Ok(rows) = daemon.app_list().await
                && let Ok(rows) = serde_json::from_value::<Vec<ActionRow>>(rows)
            {
                daemon
                    .extensions
                    .built_in(&daemon, rows.into_iter().map(|row| row.name).collect());
            }
        });
    }

    pub(crate) fn built_in(&self, daemon: &Daemon, names: HashSet<String>) {
        let differs = {
            let mut state = self.state.lock();
            let differs = state.built_in.as_ref() != Some(&names);
            state.built_in = Some(names);
            differs
        };
        if differs {
            self.reconcile(daemon, false);
        }
    }

    pub(crate) fn rows(&self) -> Vec<ActionRow> {
        let state = self.state.lock();
        state.listed.iter().map(|(row, _)| row.clone()).collect()
    }

    pub(crate) async fn run(
        &self,
        daemon: &Daemon,
        run: &RunParams,
        caller: &Actor,
    ) -> Option<Result<Value, RpcError>> {
        let listed = {
            let state = self.state.lock();
            let (row, folder) = state.listed.iter().find(|(row, _)| row.name == run.name)?;
            let loaded = state.loaded.get(folder)?;
            (row.clone(), loaded.live.clone()?, loaded.name.clone())
        };
        Some(self.run_listed(daemon, run, caller, listed).await)
    }

    async fn run_listed(
        &self,
        daemon: &Daemon,
        run: &RunParams,
        caller: &Actor,
        (row, child, extension): (ActionRow, Arc<Child>, String),
    ) -> Result<Value, RpcError> {
        let (row, child, extension) = (&row, &child, extension.as_str());
        let args = check_args(row, run)?;
        let ctx = daemon.ctx(caller.clone());
        ctx.touch(contracts::Verb::Wrote, &format!("action:{}", run.name))?;
        for pair in &run.args {
            ctx.touch(
                contracts::Verb::Wrote,
                &format!("action:{}:{}", run.name, pair.key),
            )?;
        }
        let refusal = |why: String| {
            RpcError::conflict(format!("{} of Extension {extension} {why}", run.name))
        };
        match child
            .run(&run.name, Value::Object(args), self.timeout)
            .await
        {
            Some(Ok(ran)) => {
                if let Some(failure) = &ran.failure {
                    self.problem(daemon, extension, format!("action {}: {failure}", run.name));
                }
                match ran.answer {
                    Some(answer) if answer.get("deny").is_some() => Err(RpcError::conflict(
                        answer.field("deny").as_str().unwrap_or("denied").to_owned(),
                    )),
                    Some(answer) => Ok(match answer.get("say").and_then(Value::as_str) {
                        Some(say) => json!({ "status": "done", "say": say }),
                        None => json!({ "status": "done" }),
                    }),
                    None => match ran.failure {
                        Some(failure) => Err(refusal(format!("failed: {failure}"))),
                        None => Ok(json!({ "status": "done" })),
                    },
                }
            }
            Some(Err(())) => {
                self.problem(
                    daemon,
                    extension,
                    format!(
                        "action {}: no answer within {} s",
                        run.name,
                        self.timeout.as_secs_f32()
                    ),
                );
                Err(refusal("did not answer in time".into()))
            }
            None => {
                let exit = child.exit().await;
                self.problem(
                    daemon,
                    extension,
                    format!("action {}: the process {exit} during the run", run.name),
                );
                Err(refusal(format!("failed: its process {exit}")))
            }
        }
    }
}
