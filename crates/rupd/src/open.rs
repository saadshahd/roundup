use super::*;
use std::io::Write;

impl Daemon {
    pub fn open(dir: &Path) -> Result<(Self, Watchers), OpenError> {
        Self::open_in(dir.parent().unwrap_or(dir), dir)
    }

    pub fn open_project(project: &Path, data: &Path) -> Result<(Self, Watchers), OpenError> {
        Self::open_observed(project, data, Observers::from_env())
    }

    pub fn open_observed(
        project: &Path,
        data: &Path,
        observers: Observers,
    ) -> Result<(Self, Watchers), OpenError> {
        let dir = data::project_data(data, project)?;
        data::refuse_old_data(project).map_err(OpenError::from)?;
        let home = observers.home.clone();
        let bundled = observers.bundled();
        let (daemon, watchers) = Self::open_stores(project, &dir, observers, |agents| {
            agents.with_worktree_root(data.join("worktrees"))
        })?;
        let (daemon, watchers) = match home {
            Some(home) => (
                daemon
                    .with_extensions(&home.join(".roundup/extensions"))
                    .with_config(&home.join(".roundup")),
                watchers,
            ),
            None => (daemon, watchers),
        };
        let daemon = match bundled {
            Some((folder, node)) => daemon.with_bundled_extensions(&folder, node.as_deref()),
            None => daemon,
        };
        Ok((daemon, watchers))
    }

    pub(crate) fn open_in(project: &Path, dir: &Path) -> Result<(Self, Watchers), OpenError> {
        Self::open_stores(project, dir, Observers::from_env(), |agents| agents)
    }

    pub(crate) fn open_stores(
        project: &Path,
        dir: &Path,
        observers: Observers,
        configure: impl FnOnce(agents::Agents) -> agents::Agents,
    ) -> Result<(Self, Watchers), OpenError> {
        let begun = std::time::Instant::now();
        std::fs::create_dir_all(dir)?;
        let naming = Arc::new(parking_lot::Mutex::new(data::open_naming(
            &data::naming_path(dir),
        )?));
        let db = storage::connect(dir)?;
        let storage_at = begun.elapsed();
        let bus = Bus::with_log(Arc::new(event_log::SqliteLog::from_connection(db)?));
        let mut terminals =
            terminal::Terminals::open_with(dir, bus.clone(), &agents::claude_code::MARKERS)?
                .with_input_writer(terminal_input_observer(&observers))
                .with_exit_hold(terminal_exit_observer(&observers));
        if let Some(session) = &observers.core_session {
            terminals = terminals.with_session(session.clone());
        }
        let terminals = Arc::new(terminals);
        terminals.answer_status_query(true);
        let messages = Arc::new(std::sync::OnceLock::<Arc<messages::Messages>>::new());
        let touches = Arc::new(Touches::open(dir)?);
        let todos = Arc::new(todos::Todos::open(dir, bus.clone())?);
        let wired_pads = Arc::new(std::sync::OnceLock::<Arc<pads::Pads>>::new());
        let wiring = Arc::new(DaemonWiring {
            pads: Arc::clone(&wired_pads),
            naming: Arc::clone(&naming),
            todos: Arc::clone(&todos),
            messages: Arc::clone(&messages),
            bus: bus.clone(),
            touches: Arc::clone(&touches),
        });
        let base_at = begun.elapsed();
        let order_pause = observers.order_pause;
        let agents = configure(agents::Agents::open(
            project,
            dir,
            bus.clone(),
            Arc::clone(&terminals),
            Arc::clone(&wiring) as Arc<dyn agents::Wiring>,
        )?)
        .with_wiring(wiring)
        .with_order_pause(order_pause.unwrap_or(agents::ORDER_PAUSE))
        .with_steer_effect(steer_effect_observer(&observers))
        .with_resume_effect(resume_effect_observer(&observers))
        .with_overview_hold(overview_read_observer(&observers));
        let agents = match observers.agents_clock.clone() {
            Some(path) => {
                let clock = observers::file_clock(path);
                agents.with_clock(move || clock())
            }
            None => {
                let origin = std::time::Instant::now();
                agents.with_default_awake_clock(move || {
                    i64::try_from(origin.elapsed().as_millis()).unwrap_or(i64::MAX)
                })
            }
        };
        let agents = Arc::new(agents);
        agents.hold_rail_changes();
        let agents_at = begun.elapsed();
        let agents_module: Arc<dyn Module> = agents.clone();
        let pads = Arc::new(pads::Pads::open(dir, bus.clone())?);
        let _ = wired_pads.set(Arc::clone(&pads));
        let boards = Arc::new(boards::Boards::open(dir, bus.clone())?);
        let rail = Arc::clone(&agents);
        pads.set_roster(move || {
            rail.tree()
                .unwrap_or_default()
                .into_iter()
                .filter(|node| node.kind() == contracts::agent::NodeKind::Agent)
                .map(|node| node.id.clone())
                .collect()
        });
        let publications = Arc::new(deliverables::Publications::open(dir)?);
        let mut daemon = Self {
            naming,
            modules: HashMap::new(),
            todos: Arc::clone(&todos),
            pads: Arc::clone(&pads),
            touches,
            bus: bus.clone(),
            project: std::path::absolute(project).unwrap_or_else(|_| project.to_path_buf()),
            data_dir: dir.to_path_buf(),
            project_key: dir
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default(),
            digests: Arc::new(open_digests(dir, &observers)?),
            sender: Arc::clone(&messages),
            agents: Arc::clone(&agents),
            rail: agents.clone(),
            program_statuses: Default::default(),
            terminals: Arc::clone(&terminals),
            wake_gate: Default::default(),
            wake_notify: Default::default(),
            relist: Default::default(),
            restarting: Default::default(),
            me: Default::default(),
            attest_secret: Default::default(),
            handoffs: Default::default(),
            unread: Default::default(),
            started_ms: provenance::now_ms(),
            rerouting: Default::default(),
            reports: Default::default(),
            unspooled: Default::default(),
            guests: Default::default(),
            opened: Default::default(),
            share: std::sync::OnceLock::new(),
            queue: Default::default(),
            auto: Default::default(),
            rail_told: Default::default(),
            observers: observers.clone(),
            resources: Default::default(),
            pr_watches: Arc::new(crate::pr_watch::PrWatches::open(dir.join("pr_watch.json"))),
            publications,
            prompt_effect_gate: observers.prompt_effect_gate.clone(),
            actions: Default::default(),
            extensions: extensions::Host::new(dir.join("extensions")),
            config: crate::config::Config::new(dir.to_path_buf()),
            machine_core: Default::default(),
            ask_extensions: Default::default(),
            asks: Default::default(),
            bridges: Default::default(),
            phone: Default::default(),
            refused: Default::default(),
        };
        let services_at = begun.elapsed();
        daemon.register(todos);
        daemon.register(pads);
        daemon.register(boards);
        let opened = Arc::new(messages::Messages::open_with(
            dir,
            bus,
            agents_module,
            messages_env(&observers, Arc::clone(&daemon.touches)),
        )?);
        opened.set_inbox(agents.clone());
        opened.set_rail(agents.clone());
        let recording = Arc::downgrade(&opened);
        agents.observe_inbox(Arc::new(move |id, ids| {
            if let Some(messages) = recording.upgrade() {
                messages.confirm_inbox(id, ids);
            }
        }));
        let prompted = Arc::downgrade(&opened);
        agents.observe_prompts(Arc::new(move |id, prompt| {
            let (messages, id, prompt) = (prompted.upgrade(), id.to_owned(), prompt.to_owned());
            Box::pin(async move {
                if let Some(messages) = messages {
                    messages.confirm_submitted(&id, &prompt).await;
                }
            })
        }));
        let _ = messages.set(Arc::clone(&opened));
        daemon.register(opened);
        let placement = Arc::new(agents.placement_call());
        let asks = Arc::new(agents::Asks::open(
            dir,
            daemon.bus.clone(),
            Arc::clone(&agents),
            placement,
        )?);
        daemon.ask_extensions = asks.extension_slot();
        let _ = daemon.asks.set(Arc::clone(&asks));
        daemon.register(asks);
        daemon.register(agents);
        daemon.register(terminals);
        let messages_at = begun.elapsed();
        let _ = writeln!(
            std::io::stderr(),
            "startup: stores {}",
            serde_json::json!({
                "storage_ms": storage_at.as_secs_f64() * 1e3,
                "base_ms": (base_at - storage_at).as_secs_f64() * 1e3,
                "agents_ms": (agents_at - base_at).as_secs_f64() * 1e3,
                "services_ms": (services_at - agents_at).as_secs_f64() * 1e3,
                "messages_ms": (messages_at - services_at).as_secs_f64() * 1e3,
            })
        );
        let watchers = daemon.watchers()?;
        Ok((daemon, watchers))
    }

    pub(crate) fn watchers(&self) -> Result<Watchers, OpenError> {
        Ok(Watchers {
            programs: self.terminals.subscribe_status(),
            waits: self.bus.subscribe(),
            asks: self.bus.subscribe(),
            pushes: self.bus.subscribe(),
            owners: self.bus.subscribe_after(Default::default())?,
            wakes: self.bus.subscribe(),
            resumes: self.bus.subscribe(),
            auto: self.bus.subscribe(),
            queue: self.bus.subscribe(),
            rail: self.bus.subscribe(),
            pr_watch: self.bus.subscribe(),
            acts: self.bus.subscribe(),
            #[cfg(test)]
            extra: Vec::new(),
        })
    }

    pub(crate) fn waker(&self) -> Option<wake::Waker> {
        Some(wake::Waker {
            agents: Arc::clone(&self.agents),
            reader: self.reader(),
            messages: Arc::clone(self.sender.get()?),
            digests: Arc::clone(&self.digests),
            bus: self.bus.clone(),
            gate: Arc::clone(&self.wake_gate),
            notify: Arc::clone(&self.wake_notify),
            relist: Arc::clone(&self.relist),
            clock_file: self.observers.messages_clock.clone(),
            todos: Arc::clone(&self.todos),
            ctx: Arc::new(self.ctx(Actor::daemon())),
        })
    }

    pub(crate) fn reader(&self) -> digest::Reader {
        digest::Reader::new(
            &self.modules,
            self.bus.clone(),
            Arc::clone(&self.touches),
            self.observers.digest_observer.clone(),
            self.project_key.clone(),
        )
        .with_agents(Arc::clone(&self.agents))
        .with_messages(self.sender.get().cloned())
        .with_pads(Arc::clone(&self.pads))
        .with_rail(Arc::clone(&self.rail))
    }

    pub(crate) fn register(&mut self, module: Arc<dyn Module>) {
        for namespace in module.namespaces() {
            self.modules.insert(namespace, Arc::clone(&module));
        }
    }
}

#[cfg(feature = "test-support")]
impl Daemon {
    pub fn set_agent_status_for_test(&self, id: &str, kind: contracts::Kind) {
        self.agents.set_status_for_test(
            id,
            contracts::Status {
                kind,
                label: "fixture".into(),
                since: 0,
                finished: "0".into(),
                waiting: None,
            },
        );
    }
}

impl Daemon {
    pub fn keep_spares(&self) {
        let agents = Arc::clone(&self.agents);
        agents.refresh_on_open();
        tokio::spawn(async move { agents.keep_spares().await });
    }

    pub fn end_snoozes(&self) {
        let agents = Arc::clone(&self.agents);
        tokio::spawn(async move { agents.end_snoozes().await });
    }

    pub fn save_drafts(&self) {
        let agents = Arc::clone(&self.agents);
        tokio::spawn(async move { agents.save_drafts().await });
    }

    pub fn delete_leftover_worktrees(&self) {
        self.agents.delete_leftover_worktrees();
    }

    pub async fn reattach_owners(&self) -> Result<Vec<std::path::PathBuf>, RpcError> {
        self.agents.reattach_owners().await;
        self.sender
            .get()
            .ok_or_else(|| RpcError::internal("Messages are not opened"))?
            .recover()
            .await?;
        if let Some(asks) = self.asks.get() {
            asks.recover(&self.ctx(Actor::user()))?;
        }
        Ok(self.agents.retained_sockets())
    }
}

pub struct Watchers {
    programs: tokio::sync::broadcast::Receiver<Arc<terminal::Change>>,
    waits: rpc::Live,
    pushes: rpc::Live,
    owners: rpc::Subscription,
    wakes: rpc::Live,
    resumes: rpc::Live,
    auto: rpc::Live,
    queue: rpc::Live,
    asks: rpc::Live,
    rail: rpc::Live,
    pr_watch: rpc::Live,
    acts: rpc::Live,
    #[cfg(test)]
    extra: Vec<std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send>>>,
}

impl Watchers {
    pub(crate) async fn start(self, daemon: &Daemon) -> tokio::task::JoinSet<()> {
        let (first_turn, mut first_turns) = tokio::sync::mpsc::channel(1);
        let set = self.spawn(daemon, first_turn);
        first_turns.recv().await;
        set
    }

    fn spawn(
        self,
        daemon: &Daemon,
        first_turn: tokio::sync::mpsc::Sender<std::convert::Infallible>,
    ) -> tokio::task::JoinSet<()> {
        let mut set = tokio::task::JoinSet::new();
        let todos = Arc::clone(&daemon.todos);
        set.spawn(waits::keep(
            self.waits,
            Arc::clone(&daemon.agents),
            move || {
                let todos = Arc::clone(&todos);
                async move { todos.list_all().ok() }
            },
            first_turn.clone(),
        ));
        set.spawn(Arc::clone(&daemon.program_statuses).run(
            self.programs,
            daemon.bus.clone(),
            Arc::clone(&daemon.terminals),
            Arc::clone(&daemon.agents),
        ));
        set.spawn(ask_holds::keep(
            self.asks,
            Arc::clone(&daemon.agents),
            daemon.reader(),
            Arc::clone(&daemon.sender),
            daemon.relist.requests(),
            first_turn,
        ));
        set.spawn(
            daemon
                .auto
                .watch(self.auto, daemon.reader(), Arc::clone(&daemon.todos)),
        );
        set.spawn(crate::acts::keep(self.acts, crate::acts::Acts::new(daemon)));
        set.spawn(daemon.queuer().watch(self.queue));
        set.spawn(resume_turn::resume_turns(
            daemon.reader(),
            Arc::clone(&daemon.agents),
            self.resumes,
        ));
        set.spawn(owner_told::tell_owners(daemon.reader(), self.owners));
        set.spawn(crate::pr_watch::watch(
            Arc::clone(&daemon.pr_watches),
            Arc::new(crate::pr_watch::Live {
                reader: daemon.reader(),
                agents: Arc::clone(&daemon.agents),
                todos: Arc::clone(&daemon.todos),
                me: Arc::clone(&daemon.me),
            }),
            daemon.project.clone(),
            crate::pr_watch::EVERY,
            self.pr_watch,
        ));
        if let Some(waker) = daemon.waker() {
            set.spawn(waker.run(self.wakes));
        }
        if let Some(sender) = daemon.sender.get() {
            set.spawn(workstream_state::tell_changes(
                daemon.reader(),
                Arc::clone(&daemon.sender),
                Arc::clone(&daemon.agents),
                daemon.bus.clone(),
                Arc::clone(&daemon.rail_told),
                self.rail,
            ));
            let settlements = settlement::Settlements::open(&daemon.data_dir.join("project.db"))
                .or_else(|err| {
                    log::warn!("settlement store not opened, kept in memory: {err}");
                    settlement::Settlements::in_memory()
                });
            match settlements {
                Ok(settlements) => {
                    set.spawn(digest::push_changes(
                        daemon.reader(),
                        Arc::clone(sender),
                        Arc::clone(&daemon.digests),
                        Arc::new(settlements),
                        Some(Arc::clone(&daemon.rail_told)),
                        self.pushes,
                    ));
                }
                Err(err) => {
                    log::warn!("settlement store unavailable, Digest pushes not started: {err}")
                }
            }
        }
        #[cfg(test)]
        for task in self.extra {
            set.spawn(task);
        }
        set
    }

    #[cfg(test)]
    pub(crate) fn also(&mut self, task: impl std::future::Future<Output = ()> + Send + 'static) {
        self.extra.push(Box::pin(task));
    }
}

fn open_digests(dir: &Path, observers: &Observers) -> rusqlite::Result<messages::digest::Seen> {
    let seen = messages::digest::Seen::open(dir)?;
    seen.hold_working_digests(observers.hold_working_digests);
    seen.set_clock(std::sync::Arc::new(|| {
        i64::try_from(time::OffsetDateTime::now_utc().unix_timestamp_nanos() / 1_000_000)
            .unwrap_or(i64::MAX)
    }));
    if seen.holds_working_digests() {
        log::info!("farewell digests of working children wait for the next turn");
    }
    Ok(seen)
}

#[cfg(test)]
impl Daemon {
    pub(crate) fn open_stores_idle(
        project: &Path,
        dir: &Path,
        configure: impl FnOnce(agents::Agents) -> agents::Agents,
    ) -> Result<Self, OpenError> {
        Self::open_stores(project, dir, Observers::from_env(), configure).map(|(daemon, _)| daemon)
    }

    pub(crate) fn watch(&self, watchers: Watchers) {
        watchers
            .spawn(self, tokio::sync::mpsc::channel(1).0)
            .detach_all();
    }
}

struct DaemonWiring {
    naming: Arc<parking_lot::Mutex<rusqlite::Connection>>,
    todos: Arc<todos::Todos>,
    messages: Arc<std::sync::OnceLock<Arc<messages::Messages>>>,
    bus: Bus,
    touches: Arc<Touches>,
    pads: Arc<std::sync::OnceLock<Arc<pads::Pads>>>,
}

#[async_trait::async_trait]
impl agents::Wiring for DaemonWiring {
    fn naming(&self) -> Result<agents::Naming, RpcError> {
        let settings = data::read_naming(&self.naming.lock()).map_err(RpcError::internal)?;
        Ok(agents::Naming {
            automatic_renaming: settings.automatic_renaming,
            guide: Some(settings.naming_guide),
        })
    }

    fn engines_off(&self) -> Result<Vec<String>, RpcError> {
        data::read_engines_off(&self.naming.lock()).map_err(RpcError::internal)
    }

    fn set_engine_off(&self, engine: &str, off: bool) -> Result<(), RpcError> {
        data::write_engine_off(&self.naming.lock(), engine, off).map_err(RpcError::internal)
    }

    fn engine_order(&self) -> Result<Vec<String>, RpcError> {
        data::read_engine_order(&self.naming.lock()).map_err(RpcError::internal)
    }

    fn set_engine_order(&self, order: &[String]) -> Result<(), RpcError> {
        data::write_engine_order(&self.naming.lock(), order).map_err(RpcError::internal)
    }

    fn note_start(&self, engine: &str, at: i64) -> Result<(), RpcError> {
        data::write_engine_start(&self.naming.lock(), engine, at).map_err(RpcError::internal)
    }

    fn starts_since(&self, since: i64) -> Result<Vec<(String, u32)>, RpcError> {
        data::read_engine_starts(&self.naming.lock(), since).map_err(RpcError::internal)
    }

    fn pad_waits(&self, text: &str) -> Option<String> {
        self.pads.get()?.waiting_in(text).ok().flatten()
    }

    fn counting_since(&self) -> Result<Option<i64>, RpcError> {
        data::read_counting_since(&self.naming.lock()).map_err(RpcError::internal)
    }

    fn automatic_reports(&self) -> Result<bool, RpcError> {
        data::read_reporting(&self.naming.lock())
            .map(|settings| settings.automatic_reports)
            .map_err(RpcError::internal)
    }

    async fn context(
        &self,
        nodes: Vec<contracts::agent::RailNode>,
        id: String,
    ) -> Result<Option<String>, RpcError> {
        let todos = self.todos.list_all()?;
        let context = context::compose(&nodes, &todos, &id)?;
        Ok(Some(context::text(&nodes, &context)))
    }

    async fn coordinate(
        &self,
        from: Actor,
        id: String,
        text: String,
    ) -> Result<agents::Delivery, RpcError> {
        let Some(messages) = self.messages.get() else {
            return Err(RpcError::internal("Messages are not open yet"));
        };
        let ctx = Ctx {
            actor: from,
            bus: self.bus.clone(),
            touches: Arc::clone(&self.touches),
        };
        messages
            .call(
                &ctx,
                "message.send",
                serde_json::json!({"to": id, "kind": "note", "body": text}),
            )
            .await
            .and_then(|sent| serde_json::from_value(sent).map_err(RpcError::internal))
            .map(|sent: contracts::message::Message| agents::Delivery::Sent(sent.id))
    }

    async fn inbox_listening(&self, id: String) -> bool {
        match self.messages.get() {
            Some(messages) => messages.inbox_listening(&id).await,
            None => false,
        }
    }

    async fn message_waits(&self, message: u32) -> bool {
        let Some(messages) = self.messages.get() else {
            return false;
        };
        let ctx = Ctx {
            actor: Actor::daemon(),
            bus: self.bus.clone(),
            touches: Arc::clone(&self.touches),
        };
        messages
            .call(&ctx, "message.get", serde_json::json!({"id": message}))
            .await
            .and_then(|read| serde_json::from_value(read).map_err(RpcError::internal))
            .is_ok_and(|read: contracts::message::Message| {
                read.status == contracts::message::MessageStatus::Pending
            })
    }

    async fn hand_over_todos(&self, by: Actor, from: String, to: String) -> Result<(), RpcError> {
        let ctx = Ctx {
            actor: by,
            bus: self.bus.clone(),
            touches: Arc::clone(&self.touches),
        };
        let owner = Actor {
            kind: ActorKind::Agent,
            id: to,
            parent: None,
        };
        for todo in self.todos.list_all()? {
            let owned = todo
                .owner
                .as_ref()
                .is_some_and(|o| o.kind == ActorKind::Agent && o.id == from);
            if owned && !todo.done {
                self.todos
                    .set_owner(&ctx, todo.id, Some(owner.clone()))
                    .await?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod digest_tests {
    use super::*;
    use crate::observers::hold_working_digests;

    #[test]
    fn dtc7a_the_env_setting_turns_the_hold_on_in_seen() {
        let dir = tempfile::tempdir().unwrap();
        for (raw, on) in [(Some("1"), true), (None, false)] {
            let observers = Observers {
                hold_working_digests: hold_working_digests(raw),
                ..Observers::default()
            };
            let seen = open_digests(dir.path(), &observers).unwrap();
            assert_eq!(seen.holds_working_digests(), on, "{raw:?}");
        }
    }
}

#[cfg(test)]
mod restore_tests {
    use super::*;
    use crate::test_support::REPLY_BOUND;
    use contracts::agent::WaitKind;
    use serde_json::{Value, json};
    use std::os::unix::fs::PermissionsExt;

    async fn call(daemon: &Daemon, method: &'static str, params: Value, actor: Actor) -> Value {
        let namespace = method.split_once('.').unwrap().0;
        daemon
            .reader()
            .call(namespace, method, params, actor)
            .await
            .unwrap()
    }

    fn daemon_with_fake_claude(dir: &Path) -> (Daemon, Watchers) {
        let fake = dir.join("fake-claude");
        std::fs::write(&fake, "#!/bin/sh\nif [ \"$1\" = plugin ]; then echo 'Q11 runtime hook closure: 1 pass'; exit 0; fi\nwhile read line; do :; done\n").unwrap();
        std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
        let rup = dir.join("rup");
        std::fs::write(&rup, "").unwrap();
        let launcher = agents::claude_code::Launcher::new(
            fake.to_str().unwrap(),
            dir.join("claude.json"),
            rup,
            None,
        );
        Daemon::open_stores(dir, &dir.join("data"), Observers::from_env(), |own| {
            own.with_launcher_for_test(launcher)
        })
        .unwrap()
    }

    #[tokio::test]
    async fn a33_rpw4_saved_waits_are_listed_once_the_watchers_start() {
        let dir = tempfile::tempdir().unwrap();
        let (daemon, watchers) = daemon_with_fake_claude(dir.path());
        let name = json!({"name": "Ship"});
        let node = call(&daemon, "rail.createWorkstream", name, Actor::user()).await;
        let door = node["id"].as_str().unwrap().to_owned();
        call(
            &daemon,
            "rail.startDoor",
            json!({"id": door}),
            Actor::user(),
        )
        .await;
        let child = json!({"name": "alpha", "parent": door, "cwd": dir.path()});
        let child = crate::auto_tests::call(&daemon, "agent.spawn", child).await;
        let child = child["id"].as_str().unwrap().to_owned();
        let as_door = Actor {
            kind: ActorKind::Agent,
            id: door.clone(),
            parent: None,
        };
        let mut todos = Vec::new();
        for title in ["blocker", "blocked"] {
            let params = json!({"title": title});
            todos.push(call(&daemon, "todo.create", params, as_door.clone()).await["id"].clone());
        }
        let blocked = json!({"id": todos[1], "blockers": [todos[0]]});
        call(&daemon, "todo.setBlockers", blocked, as_door).await;
        let messages = daemon.sender.get().unwrap();
        messages
            .save_wake(&door, &[child], false, &[], 0, None)
            .unwrap();

        let _running = watchers.start(&daemon).await;

        let listed = || {
            let tree = daemon.rail.tree().unwrap();
            let node = tree.iter().find(|node| node.id == door).unwrap();
            let waits = node.door().unwrap().waits.iter();
            waits.map(|wait| wait.kind).collect::<Vec<WaitKind>>()
        };
        let kinds = crate::test_support::until(REPLY_BOUND, "both waits listed", || {
            Some(listed()).filter(|kinds| kinds == &[WaitKind::Wake, WaitKind::TodoBlocker])
        })
        .await;
        assert_eq!(kinds, [WaitKind::Wake, WaitKind::TodoBlocker]);
    }
}
