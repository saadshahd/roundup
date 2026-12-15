//! UA1–UA8: the Extension host. Each Extension of the owner's folder runs in its own child
//! process (`child.rs`); the host lists the actions its `register` declared, runs them by name,
//! enforces `permissions` on the child's `$` calls and keeps a bad Extension from the Daemon.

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
mod lease;
mod manifest;
mod node;
mod panels;
mod record;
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

use contracts::action::{ActionArg, ActionRow, ArgType, ExtensionProblem, RunParams};
use contracts::extension::{Capability, StopReason};
use contracts::{Actor, EventData};
use rpc::{RpcError, code};
use serde_json::{Map, Value, json};
use tokio::sync::mpsc;

use crate::Daemon;
use approvals::Approvals;
use child::{Child, Ended, Started};
use manifest::Manifest;
use panels::Renders;
use supervise::{Holds, Supervision};

/// UA6, UA8: how long a `register` or a hook may take.
const CALL_TIMEOUT: Duration = Duration::from_secs(10);
/// How long saves are gathered into one rescan.
const SETTLE: Duration = Duration::from_millis(150);

const NODE_MISSING: &str =
    "node was not found on the PATH; install Node.js (https://nodejs.org) and restart roundup";

/// The Extensions folder's state, shared by the loader, the runs and the `$` calls.
pub(crate) struct Host {
    dir: PathBuf,
    node: OsString,
    timeout: Duration,
    started: AtomicBool,
    state: Mutex<State>,
    /// EP5: what the owner approved, by folder.
    approvals: Approvals,
    /// EP15: the folders the owner stopped.
    holds: Holds,
    /// HU29: the folder of the Extensions that come with roundup, loaded beside the owner's own.
    bundled: Option<PathBuf>,
    /// `$.store`: per Extension folder (EP6); the Project database keeps it across a restart (EP23).
    store: Mutex<Option<store::Store>>,
    /// EP8: the render counter, open once the Daemon has its Project database.
    renders: Mutex<Option<Renders>>,
    /// EP9: makes each click's id unique within this start.
    clicks: AtomicU64,
    /// EP13: the Agents an Extension granted `agents.place` started, by id, to its folder.
    placements: Mutex<HashMap<String, String>>,
    /// HU4: `(Todo, Extension folder, Agent id)` for each placed Agent started for a Todo.
    todo_agents: Mutex<Vec<(u32, String, String)>>,
    /// HU4b: the Agents an Extension granted `todos.own` started and that have not ended, by id, to its folder.
    heard_agents: Mutex<HashMap<String, String>>,
    /// HU86: the Agents already told `idle` for the turn they are in.
    idled: Mutex<std::collections::HashSet<String>>,
    /// HU4: `todo` frames for an Extension that was not running, by Actor id, sent once it runs.
    unheard: Mutex<Vec<(String, contracts::extension::ToExtension)>>,
    daemon: Mutex<Weak<Daemon>>,
    /// One scan at a time.
    scanning: tokio::sync::Mutex<()>,
}

#[derive(Default)]
struct State {
    /// By folder name, so the order of the list is the folders' own.
    loaded: BTreeMap<String, Loaded>,
    /// The App's own names, once it has answered a list.
    built_in: Option<HashSet<String>>,
    /// Problems already raised for a (Extension, action, rule), so a recheck raises none twice.
    reported: HashSet<(String, String, &'static str)>,
    /// The User actions now listed, with the folder that owns each.
    listed: Vec<(ActionRow, String)>,
    /// EP14: how each `service` Extension is doing, by folder name.
    supervised: HashMap<String, Supervision>,
}

struct Loaded {
    fingerprint: String,
    name: String,
    uses: Vec<Capability>,
    granted: Vec<Capability>,
    declared: Vec<ActionRow>,
    live: Option<Arc<Child>>,
    /// EP8: the panel it shows now; a reload or an exit leaves none, so an old click is stale.
    shown: Option<panels::Shown>,
    /// EP10: its latest `health` note, for its node.
    health: Option<String>,
    /// HU9: the settings its manifest declares.
    settings: Vec<contracts::extension::SettingDecl>,
    /// HU10: the one line its manifest gives for what it does.
    description: Option<String>,
    /// HU9: it declares settings and this Project has not turned it on, so it runs nowhere here.
    off: bool,
}

impl Host {
    pub(crate) fn new(dir: PathBuf) -> Self {
        let beside = |name: &str| {
            dir.parent()
                .filter(|parent| !parent.as_os_str().is_empty())
                .map(|parent| parent.join(name))
        };
        Self {
            approvals: Approvals::load(beside("extension-approvals.json")),
            holds: Holds::load(beside("extension-stopped.json")),
            dir,
            bundled: None,
            node: "node".into(),
            timeout: CALL_TIMEOUT,
            started: AtomicBool::new(false),
            state: Mutex::default(),
            store: Mutex::new(None),
            renders: Mutex::new(None),
            clicks: AtomicU64::new(0),
            placements: Mutex::default(),
            todo_agents: Mutex::default(),
            heard_agents: Mutex::default(),
            idled: Mutex::default(),
            unheard: Mutex::default(),
            daemon: Mutex::new(Weak::new()),
            scanning: tokio::sync::Mutex::new(()),
        }
    }

    #[cfg(test)]
    pub(crate) fn for_test(dir: PathBuf, node: &str, timeout: Duration) -> Self {
        Self {
            node: node.into(),
            timeout,
            ..Self::new(dir)
        }
    }

    /// Starts the loader once, after the Daemon serves its socket (UA1).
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
            Ok(opened) => *self.store.lock() = Some(opened),
            Err(err) => log::warn!("extension store not opened, $.store.set refused: {err}"),
        }
        Self::run_leases(Arc::clone(daemon));
        Self::run_owed_ci(Arc::clone(daemon));
        tokio::spawn(todo_frame::hear_agents_end(
            daemon.bus.subscribe(),
            Arc::downgrade(daemon),
        ));
        let daemon = Arc::clone(daemon);
        tokio::spawn(async move {
            let host = &daemon.extensions;
            let (changes, mut changed) = mpsc::unbounded_channel();
            // Kept alive for as long as this task runs.
            let _watcher = host.watch(changes);
            host.scan(&daemon).await;
            while let Some(mut touched) = changed.recv().await {
                // Debounce: scan once the folder has been quiet for SETTLE.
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

    /// Loads what changed since the last scan: a new or saved Extension, a removed one.
    async fn scan(&self, daemon: &Arc<Daemon>) {
        self.scan_of(daemon, None).await;
    }

    /// OC8711e: `scan` for the Extensions `names` only; an empty set reads nothing.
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
            // EP5: another Daemon's approval, written since this one loaded, grants at this check.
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

    /// Loads one folder: a bad one adds nothing, and a reload that fails keeps the last good one.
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
            if self.holds.holds(&folder_name) {
                self.hold(&folder_name);
                self.remember(&folder_name, print, Some(&manifest));
                if let Some(old) = self.take_live(daemon, &folder_name) {
                    old.end(StopReason::Reload).await;
                }
                daemon.bus.emit(Actor::daemon(), EventData::RailChanged);
                return;
            }
            self.begin(&folder_name);
            // EP14: a reload is a stop and a start, so the old process ends before the new one starts.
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
        let old = {
            let mut state = self.state.lock();
            state.reported.retain(|(ext, ..)| *ext != name);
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
                    description: manifest.description.clone(),
                    off: false,
                },
            )
        };
        if let Some(child) = old.and_then(|old| old.live) {
            child.stop();
        }
        self.tell_unheard(&folder_name, &child).await;
        self.problems_of_declaring(daemon, &name, causes);
        self.reconcile(daemon, true);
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
                code: None,
            });
            daemon
                .extensions
                .exited(&daemon, &folder_name, &child, ended);
        });
    }

    /// A folder that failed to load stays known, so an unchanged one is not tried again; what was
    /// last good stays too. A service that did not start keeps its manifest's facts, so its node
    /// reads why.
    fn remember(&self, folder: &str, print: String, manifest: Option<&Manifest>) {
        let mut state = self.state.lock();
        let loaded = state.loaded.entry(folder.into()).or_insert_with(|| Loaded {
            fingerprint: String::new(),
            name: folder.into(),
            uses: Vec::new(),
            granted: Vec::new(),
            declared: Vec::new(),
            live: None,
            shown: None,
            health: None,
            settings: Vec::new(),
            description: None,
            off: false,
        });
        loaded.fingerprint = print;
        if let Some(manifest) = manifest {
            loaded.name.clone_from(&manifest.name);
            loaded.uses.clone_from(&manifest.uses);
            loaded.granted.clone_from(&manifest.granted);
            loaded.settings.clone_from(&manifest.settings);
            loaded.description.clone_from(&manifest.description);
        }
    }

    /// Starts the child and waits for its `register` (UA8: never longer than the timeout).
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
        // HU2: `register` may call roundup, so calls are answered before it returns, under the same gates.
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
                "{}: the process exited before register finished",
                manifest.module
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

    /// The child ended (UA6): its actions leave the list until it reloads.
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
        if service {
            // EP14: a service's exit shows on its own node, never as a problem.
            self.after_exit(daemon, folder, ended.code);
            daemon.bus.emit(Actor::daemon(), EventData::RailChanged);
        } else if ended.in_flight == 0 {
            // A run in flight raises the problem of its own failure.
            self.problem(
                daemon,
                &name,
                "the Extension's process exited; its actions are unlisted until it reloads".into(),
            );
        }
        self.reconcile(daemon, true);
    }

    /// Answers the `$` calls of one child, each in its own task.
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

    /// UA4: a `$.<permission>.<fn>` call of an Extension, refused unless the manifest declares it.
    async fn call(
        &self,
        daemon: &Arc<Daemon>,
        manifest: &Manifest,
        path: &str,
        params: Value,
    ) -> Result<Value, RpcError> {
        let (permission, function) = path.split_once('.').unwrap_or((path, ""));
        if matches!(permission, "github" | "ci") {
            return self.github_call(daemon, manifest, path, params).await;
        }
        // HU79: the Project's folder, which an Agent an Extension starts must sit in; it holds no secret and needs no grant.
        if path == "daemon.ping" {
            return Self::dispatch_as(daemon, manifest, path, params).await;
        }
        // MC45, MC46: no permission reaches an alert, a Message topic or a way to interrupt.
        let topic = params
            .as_str()
            .or_else(|| params.get("topic").and_then(Value::as_str));
        let panel_granted = manifest.granted.contains(&Capability::Panel);
        let refused = crate::attention::refusal_for(path, panel_granted).or_else(|| {
            topic
                .and_then(crate::attention::refusal)
                .filter(|_| permission == "bus")
        });
        if let Some(cause) = refused {
            return Err(RpcError::forbidden(format!(
                "$.{path} of {}: {cause}",
                manifest.name
            )));
        }
        if permission == "settings" {
            return match function {
                "get" => Self::settings_get(daemon, manifest),
                "set" => self.settings_set(daemon, manifest, params),
                _ => Err(RpcError::method_not_found(path)),
            };
        }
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
        match permission {
            "clock" if function == "now" => {
                Ok(json!(u64::try_from(provenance::now_ms()).unwrap_or(0)))
            }
            "store" => self.store_call(&manifest.dir, function, params),
            "agents" | "todos" | "pads" | "project" | "models" => {
                let namespace = if permission == "models" {
                    permission
                } else {
                    permission.trim_end_matches('s')
                };
                let method = format!("{namespace}.{function}");
                let place = permission == "agents"
                    && function == "spawn"
                    && manifest.granted.contains(&Capability::AgentsPlace);
                let mut params = params;
                let mut for_todo = None;
                if place {
                    Self::without_parent(&mut params);
                    for_todo = Self::without_todo(&mut params);
                }
                let result = Self::dispatch_as(daemon, manifest, &method, params).await?;
                let started = result.get("id").and_then(Value::as_str);
                if let Some(id) = started.filter(|_| permission == "agents" && function == "spawn")
                {
                    self.hear_end_of(id, manifest);
                }
                if let Some(id) = started.filter(|_| place) {
                    self.placed(id.to_owned(), &manifest.dir);
                    if let Some(todo) = for_todo {
                        self.todo_agents
                            .lock()
                            .push((todo, manifest.dir.clone(), id.to_owned()));
                    }
                    daemon.bus.emit(Actor::daemon(), EventData::RailChanged);
                }
                Ok(result)
            }
            _ => Err(RpcError::method_not_found(path)),
        }
    }

    /// `$.store.get(key)`, `.set({key, value})`, `.delete(key)`.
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

    /// Derives the listed User actions from what the Extensions declared (UA3), raising one
    /// problem per rule broken, and announces a change (UA7).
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

    /// UA3: the App registered; its names are read and the check runs again.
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

    /// The App's names, as it last answered a list; the check of UA3 runs again with them.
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

    /// The User actions now listed (UA1).
    pub(crate) fn rows(&self) -> Vec<ActionRow> {
        let state = self.state.lock();
        state.listed.iter().map(|(row, _)| row.clone()).collect()
    }

    /// UA5: runs a listed User action as `caller`. `None` when `name` is not one, so the App's relay goes on.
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
                    Some(_) => Ok(json!({ "status": "done" })),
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
                self.problem(
                    daemon,
                    extension,
                    format!("action {}: the process exited during the run", run.name),
                );
                Err(refusal("failed: its process exited".into()))
            }
        }
    }
}

/// The rows an Extension's `register` declared, with a cause for each declaration that is not one
/// (UA3's `pattern`, a malformed argument).
fn declared_rows(actions: &[Value]) -> (Vec<ActionRow>, Vec<String>) {
    let mut rows: Vec<ActionRow> = Vec::new();
    let mut causes = Vec::new();
    for spec in actions {
        let name = spec["name"].as_str().unwrap_or_default();
        if !valid_name(name) {
            causes.push(format!(
                "action {name}: the name must be lowercase noun.verb (rule pattern)"
            ));
            continue;
        }
        let args: Vec<ActionArg> = match spec.get("args").cloned() {
            None | Some(Value::Null) => Vec::new(),
            Some(args) => match serde_json::from_value(args) {
                Ok(args) => args,
                Err(err) => {
                    causes.push(format!("action {name}: its args are not valid: {err}"));
                    continue;
                }
            },
        };
        if rows.iter().any(|row| row.name == name) {
            continue;
        }
        rows.push(ActionRow {
            name: name.into(),
            label: spec["label"].as_str().unwrap_or(name).into(),
            keys: String::new(),
            args,
            available: true,
            cause: None,
            source: Some("user".into()),
            summary: None,
        });
    }
    (rows, causes)
}

/// NA1's pattern: `noun.verb`, each lowercase words joined by `-`.
fn valid_name(name: &str) -> bool {
    let word = |part: &str| {
        !part.is_empty()
            && part
                .split('-')
                .all(|w| !w.is_empty() && w.bytes().all(|b| b.is_ascii_lowercase()))
    };
    name.split_once('.')
        .is_some_and(|(noun, verb)| word(noun) && word(verb))
}

/// NA3: the arguments the hook sees, typed, or `INVALID_PARAMS` naming the one that is wrong.
fn check_args(row: &ActionRow, run: &RunParams) -> Result<Map<String, Value>, RpcError> {
    let invalid = |message: String| RpcError::new(code::INVALID_PARAMS, message);
    let mut args = Map::new();
    for pair in &run.args {
        let Some(arg) = row.args.iter().find(|arg| arg.key == pair.key) else {
            let known: Vec<_> = row.args.iter().map(|arg| arg.key.as_str()).collect();
            return Err(invalid(format!(
                "unknown argument \"{}\" for {}; its arguments: {}",
                pair.key,
                row.name,
                if known.is_empty() {
                    "none".into()
                } else {
                    known.join(", ")
                }
            )));
        };
        let value = match arg.kind {
            ArgType::String => json!(pair.value),
            ArgType::Integer => {
                let number: i64 = pair.value.parse().map_err(|_| {
                    invalid(format!(
                        "argument \"{}\" must be an integer, not \"{}\"",
                        arg.key, pair.value
                    ))
                })?;
                if arg.min.is_some_and(|min| number < min)
                    || arg.max.is_some_and(|max| number > max)
                {
                    return Err(invalid(format!(
                        "argument \"{}\" is out of bounds ({}..{})",
                        arg.key,
                        arg.min.map_or("-∞".into(), |n| n.to_string()),
                        arg.max.map_or("∞".into(), |n| n.to_string())
                    )));
                }
                json!(number)
            }
            ArgType::Boolean => match pair.value.as_str() {
                "true" => json!(true),
                "false" => json!(false),
                other => {
                    return Err(invalid(format!(
                        "argument \"{}\" must be true or false, not \"{other}\"",
                        arg.key
                    )));
                }
            },
            ArgType::Choice => {
                let options = arg.options.clone().unwrap_or_default();
                if !options.contains(&pair.value) {
                    return Err(invalid(format!(
                        "argument \"{}\" must be one of {}, not \"{}\"",
                        arg.key,
                        options.join(", "),
                        pair.value
                    )));
                }
                json!(pair.value)
            }
        };
        args.insert(arg.key.clone(), value);
    }
    if let Some(missing) = row
        .args
        .iter()
        .find(|arg| arg.required && !args.contains_key(&arg.key))
    {
        return Err(invalid(format!(
            "argument \"{}\" is required for {}",
            missing.key, row.name
        )));
    }
    Ok(args)
}
