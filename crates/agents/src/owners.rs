use super::*;
use crate::core::here;

pub struct LostChild {
    pub id: String,
    pub name: String,
    pub path: PathBuf,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Stored {
    attempt: Ordinal,
    core_id: String,
    cwd: String,
    cols: u16,
    rows: u16,
    program: String,
    #[serde(default)]
    input_started: bool,
    #[serde(default)]
    inbox: Option<PathBuf>,
    #[serde(default)]
    socket: Option<PathBuf>,
    #[serde(default)]
    background: Option<claude_code::background::Retained>,
    #[serde(default)]
    status: Option<Status>,
    #[serde(default)]
    channel: Option<Channel>,
    #[serde(default)]
    draft: Option<terminal::Draft>,
}

impl Agents {
    pub(super) async fn save_owner_on_core(
        &self,
        id: &str,
        terminal_id: &str,
        inherited: Option<PathBuf>,
    ) -> Result<(), RpcError> {
        let (launcher, id, terminal_id) =
            (self.launcher.clone(), id.to_owned(), terminal_id.to_owned());
        self.shared
            .on_state(here!(), move |state| {
                state.save_owner_with(&launcher, &id, &terminal_id, inherited)
            })
            .await
    }
}

impl crate::core::State<'_> {
    pub(super) fn save_owner_with(
        &self,
        launcher: &Launcher,
        id: &str,
        terminal_id: &str,
        inherited: Option<PathBuf>,
    ) -> Result<(), RpcError> {
        let shared = self.shared();
        let Some((core_id, adopted)) = shared.terminals.core_record(terminal_id)? else {
            return Ok(());
        };
        let Some(attempt) = self.rail().node(crate::rail::agent_id(id)?)?.attempt() else {
            return Ok(());
        };
        let (status, channel, background) = {
            let runs = self.runs();
            let live = match runs.slot(id) {
                Some(Slot::Running(run)) if run.attempt() == attempt.as_str() => {
                    Some((run.view().status.clone(), run.view().retained.clone()))
                }
                _ => None,
            };
            let channel = runs
                .agent(id)
                .and_then(|agent| agent.facts.channel.clone())
                .filter(|(of, _)| of == attempt.as_str())
                .map(|(_, channel)| channel);
            let (status, background) = live.unwrap_or_default();
            (status, channel, background)
        };
        let file = shared.owner_file(id);
        let socket = match std::fs::read(&file)
            .ok()
            .and_then(|body| serde_json::from_slice::<Stored>(&body).ok())
        {
            Some(kept) if kept.core_id == core_id && kept.socket.is_some() => kept.socket,
            _ => inherited,
        };
        let stored = Stored {
            attempt,
            core_id,
            cwd: adopted.cwd,
            cols: adopted.cols,
            rows: adopted.rows,
            program: adopted.program,
            input_started: matches!(self.runs().slot(id), Some(Slot::Running(run)) if run.input_started()),
            inbox: Some(launcher.socket_path(id).map_err(RpcError::internal)?),
            socket,
            background,
            status,
            channel,
            draft: Some(adopted.draft),
        };
        std::fs::create_dir_all(shared.rail_view.data_dir.join("owners"))
            .map_err(RpcError::internal)?;
        stored.write(&file)
    }
}

impl Stored {
    fn write(&self, path: &Path) -> Result<(), RpcError> {
        let mut file = tempfile::NamedTempFile::new_in(
            path.parent()
                .ok_or_else(|| RpcError::internal("owners file has no directory"))?,
        )
        .map_err(RpcError::internal)?;
        let body = serde_json::to_vec(self).map_err(RpcError::internal)?;
        std::io::Write::write_all(&mut file, &body).map_err(RpcError::internal)?;
        file.persist(path).map_err(RpcError::internal)?;
        Ok(())
    }
}

impl Agents {
    pub async fn reattach_owners(&self) -> Vec<String> {
        let records: Vec<(String, PathBuf)> = std::fs::read_dir(self.dir.join("owners"))
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|entry| {
                let path = entry.path();
                Some((path.file_stem()?.to_str()?.to_owned(), path))
            })
            .collect();
        let mut kept = Vec::new();
        for (id, path) in &records {
            let wire = id.clone();
            let current = self
                .shared
                .on_state(here!(), move |state| {
                    crate::rail::agent_id(&wire)
                        .and_then(|id| state.rail().node(id))
                        .ok()
                        .and_then(|node| node.attempt())
                })
                .await;
            let stored = std::fs::read(path)
                .ok()
                .and_then(|body| serde_json::from_slice::<Stored>(&body).ok())
                .filter(|stored| current.as_ref() == Some(&stored.attempt));
            if let Some(stored) = stored
                && self.reattach(id, stored).await
            {
                kept.push(id.clone());
            }
        }
        let running = self.reconcile_core().await;
        let terminals_known = running.is_some();
        for listed in running.into_iter().flatten() {
            if !kept.contains(&listed.agent) {
                let id = listed.agent.clone();
                if self.attach_listed(listed).await {
                    kept.push(id);
                }
            }
        }
        self.restore_user_shells().await;
        for (id, path) in &records {
            if !kept.contains(id) {
                let _ = std::fs::remove_file(path);
                self.shared.keep_lost(id).await;
            }
        }
        if terminals_known {
            self.shared.know_terminals();
        }
        self.shared.resume_order_retries().await;
        self.shared.rearm_first_prompt_bounds().await;
        kept
    }

    pub fn lost_children(&self) -> Vec<LostChild> {
        let ids = self
            .shared
            .ending
            .lost
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        ids.into_iter()
            .filter_map(|id| {
                let node = self.shared.node(&id).ok()?;
                let folder = self.shared.worktree_of(&id).ok()??;
                Some(LostChild {
                    id,
                    name: node.base.name,
                    path: folder.path,
                })
            })
            .collect()
    }

    async fn restore_user_shells(&self) {
        let Ok(nodes) = self
            .shared
            .on_state(here!(), |state| state.rail().tree())
            .await
        else {
            return;
        };
        let owners: Vec<String> = nodes.into_iter().map(|node| node.base.id).collect();
        let project = self.project_dir().to_string_lossy().into_owned();
        self.shared
            .terminals
            .restore_user_shells(&project, &self.dir.to_string_lossy(), &owners)
            .await;
    }

    async fn reconcile_core(&self) -> Option<Vec<terminal::reconcile::Listed>> {
        if self.forked {
            return None;
        }
        let ids: Vec<String> = match self
            .shared
            .on_state(here!(), |state| state.rail().tree())
            .await
        {
            Ok(nodes) => nodes.into_iter().map(|node| node.base.id).collect(),
            Err(_) => return None,
        };
        let project = self.project_dir().to_string_lossy().into_owned();
        self.shared
            .terminals
            .reconcile_at_open(&project, &ids)
            .await
            .map(|(_, live)| live)
            .ok()
    }

    pub(super) async fn attach_live(&self, id: &str) -> bool {
        let wire = id.to_owned();
        let machine = self
            .shared
            .on_state(here!(), move |state| {
                if !holds_no_live_run(state.runs().slot(&wire)) {
                    return None;
                }
                crate::rail::agent_id(&wire)
                    .and_then(|id| state.rail().node(id))
                    .map(|node| node.machine())
                    .ok()
            })
            .await;
        let Some(machine) = machine else {
            return false;
        };
        let project = self.project_dir().to_string_lossy().into_owned();
        match self
            .shared
            .terminals
            .live_program(machine.as_deref(), &project, id)
            .await
        {
            Some(listed) if self.forked => {
                let own = std::fs::read(self.shared.owner_file(id))
                    .ok()
                    .and_then(|body| serde_json::from_slice::<Stored>(&body).ok())
                    .is_some_and(|stored| stored.core_id == listed.address);
                own && self.attach_listed(listed).await
            }
            Some(listed) => self.attach_listed(listed).await,
            None => false,
        }
    }

    async fn attach_listed(&self, listed: terminal::reconcile::Listed) -> bool {
        let id = listed.agent.as_str();
        let Some(attempt) = listed.attempt.as_deref().and_then(Ordinal::parse) else {
            return false;
        };
        let saved = std::fs::read(self.shared.owner_file(id))
            .ok()
            .and_then(|body| serde_json::from_slice::<Stored>(&body).ok())
            .filter(|stored| stored.core_id == listed.address && stored.attempt == attempt);
        let (cols, rows) = self.default_terminal_size();
        let stored = saved.unwrap_or_else(|| Stored {
            attempt,
            core_id: listed.address.clone(),
            cwd: listed.cwd.clone(),
            cols,
            rows,
            program: listed.program.clone(),
            input_started: self.shared.owner_input_started(id),
            inbox: listed
                .inbox
                .clone()
                .or_else(|| self.launcher.socket_path(id).ok()),
            socket: listed.socket.clone(),
            background: None,
            status: None,
            channel: None,
            draft: None,
        });
        let socket = stored.socket.clone().or(listed.socket);
        if !self.reattach(id, stored).await {
            return false;
        }
        self.save_current_owner(id, socket).await;
        true
    }

    pub(super) async fn save_current_owner(&self, id: &str, inherited: Option<PathBuf>) {
        let (target, launcher) = (id.to_owned(), self.launcher.clone());
        self.shared
            .on_state(here!(), move |state| {
                let terminal = match state.runs().slot(&target) {
                    Some(Slot::Running(run)) => run.terminal_id().to_owned(),
                    _ => return,
                };
                if let Err(error) = state.save_owner_with(&launcher, &target, &terminal, inherited)
                {
                    log::warn!("agents: could not save {target}'s owner: {error}");
                }
            })
            .await;
    }

    pub async fn save_drafts(&self) {
        let mut saved = self.drafts().await;
        loop {
            self.shared.terminals.draft_moved().await;
            let now = self.drafts().await;
            for (id, terminal, draft) in &now {
                let was = saved
                    .iter()
                    .find(|(_, t, _)| t == terminal)
                    .map_or(terminal::Draft::Clear, |(_, _, was)| *was);
                if was != *draft {
                    self.save_current_owner(id, None).await;
                }
            }
            saved = now;
        }
    }

    pub async fn reads_input(&self, id: &str) -> bool {
        let key = id.to_owned();
        let terminal = self
            .shared
            .on_state(here!(), move |state| match state.runs().slot(&key) {
                Some(Slot::Running(run)) if !run.ended() => Some(run.terminal_id().to_owned()),
                _ => None,
            })
            .await;
        terminal.is_some_and(|terminal| self.shared.terminals.takes_paste(&terminal))
    }

    pub async fn clear_draft(&self, id: &str) {
        let key = id.to_owned();
        let terminal = self
            .shared
            .on_state(here!(), move |state| match state.runs().slot(&key) {
                Some(Slot::Running(run)) => Some(run.terminal_id().to_owned()),
                _ => None,
            })
            .await;
        if let Some(terminal) = terminal {
            self.shared.terminals.clear_draft(&terminal);
        }
    }

    pub async fn user_typed(&self) {
        self.shared.terminals.user_typed().await;
    }

    pub fn draft_idle(&self, id: &str) -> Option<std::time::Duration> {
        let terminal = match self.shared.runs().slot(id) {
            Some(Slot::Running(run)) => run.terminal_id().to_owned(),
            _ => return None,
        };
        if self.shared.terminals.draft(&terminal)? == terminal::Draft::Clear {
            return None;
        }
        Some(
            self.shared
                .terminals
                .last_user_input(&terminal)
                .map_or(std::time::Duration::MAX, |at| at.elapsed()),
        )
    }

    async fn drafts(&self) -> Vec<(String, String, terminal::Draft)> {
        self.shared
            .on_state(here!(), |state| {
                let terminals: Vec<(String, String)> = state
                    .runs()
                    .iter()
                    .filter_map(|(id, agent)| match &agent.slot {
                        Slot::Running(run) => Some((id.to_string(), run.terminal_id().to_owned())),
                        _ => None,
                    })
                    .collect();
                terminals
                    .into_iter()
                    .filter_map(|(id, terminal)| {
                        let draft = state.shared().terminals.draft(&terminal)?;
                        Some((id, terminal, draft))
                    })
                    .collect()
            })
            .await
    }

    pub fn on_rail(&self, wire: &str) -> bool {
        AgentId::parse(wire).is_none_or(|id| self.shared.rail().has(id).unwrap_or(true))
    }

    pub fn retained_sockets(&self) -> Vec<PathBuf> {
        let Ok(entries) = std::fs::read_dir(self.dir.join("owners")) else {
            return Vec::new();
        };
        let mut sockets: Vec<PathBuf> = entries
            .flatten()
            .filter_map(|entry| std::fs::read(entry.path()).ok())
            .filter_map(|body| serde_json::from_slice::<Stored>(&body).ok())
            .filter_map(|stored| stored.socket)
            .collect();
        sockets.sort();
        sockets.dedup();
        sockets
    }

    async fn reattach(&self, id: &str, stored: Stored) -> bool {
        let unrecorded = stored.socket.is_none();
        let wire = id.to_owned();
        let read = self
            .shared
            .on_state(here!(), move |state| {
                let rail = state.rail();
                match (
                    crate::rail::agent_id(&wire).and_then(|id| rail.node(id)),
                    crate::rail::agent_id(&wire).and_then(|id| rail.conversation(id)),
                ) {
                    (Ok(node), Ok(conversation)) => Some((node, conversation)),
                    _ => None,
                }
            })
            .await;
        let Some((node, conversation)) = read else {
            return false;
        };
        let adopted = terminal::Adopted {
            cwd: stored.cwd.clone(),
            cols: stored.cols,
            rows: stored.rows,
            program: stored.program.clone(),
            machine: node.machine(),
            draft: stored.draft.unwrap_or(terminal::Draft::Unknown),
            found: true,
        };
        let Ok(spawned) = self
            .shared
            .terminals
            .reattach(&stored.core_id, adopted, None)
            .await
        else {
            return false;
        };
        let cwd = conversation.map_or_else(
            || self.project_dir().to_string_lossy().into_owned(),
            |(_, cwd)| cwd,
        );
        let Ok(adapter) = crate::models::adapter(node.engine().as_deref()) else {
            return false;
        };
        let clock = Arc::clone(&self.shared.clock);
        let mut fold = Fold::new(adapter.starting(move || clock()));
        let (wire, attempt) = (id.to_owned(), stored.attempt.clone());
        let read = self
            .shared
            .on_state(here!(), move |state| {
                let rail = state.rail();
                let agent = crate::rail::agent_id(&wire)?;
                let ordered = rail.first_instruction(agent, attempt.as_str())?.is_some();
                let unreceived = adapter.delivers_prompt()
                    && rail.first_instruction_unreceived(agent, attempt.as_str())?;
                let finished = crate::rail_view::finished_of(&rail, &wire).unwrap_or_default();
                Ok::<_, crate::rail::error::StoreError>((finished, ordered, unreceived))
            })
            .await;
        let (finished, ordered, launch_unreceived) = match read {
            Ok(read) => read,
            Err(error) => {
                log::warn!("agents: {id} is not reattached, its first order was not read: {error}");
                return false;
            }
        };
        fold.observe(Observation::Finished(finished));
        if let Some(kept) = stored.background {
            fold.observe(Observation::Resumed(kept));
        }
        let status = stored
            .status
            .filter(|s| !matches!(s.kind, Kind::Error | Kind::Done));
        let saved_status = status
            .as_ref()
            .is_some_and(|s| !(s.kind == Kind::Working && s.label == "starting"));
        if let Some(status) = status {
            fold.observe(Observation::Restored(status));
        }
        let run = Run::reattached(
            fold,
            stored.attempt.clone(),
            spawned.id.clone(),
            cwd,
            stored.input_started || ordered,
            launch_unreceived,
        );
        let (wire, placed_attempt, terminal, channel) = (
            id.to_owned(),
            stored.attempt.clone(),
            spawned.id.clone(),
            stored.channel,
        );
        let placed = self
            .shared
            .on_state(here!(), move |state| {
                let mut rail = state.rail();
                let mut runs = state.runs();
                if !holds_no_live_run(runs.slot(&wire)) {
                    false
                } else if crate::rail::agent_id(&wire)
                    .and_then(|id| {
                        rail.set_attempt(id, &placed_attempt)?;
                        rail.attach_terminal(id, &terminal)
                    })
                    .is_ok()
                {
                    runs.put(&wire, Slot::Running(run));
                    if let (Some(channel), Some(agent)) = (channel, runs.agent_mut(&wire)) {
                        agent.facts.channel = Some((placed_attempt.to_string(), channel));
                    }
                    true
                } else {
                    false
                }
            })
            .await;
        if !placed {
            return false;
        }
        if let Some(inbox) = &stored.inbox {
            self.launcher.reattach_inbox(id, inbox);
        }
        if stored.channel.is_none() {
            self.shared.watch_channel(id, stored.attempt.as_str());
        }
        if !saved_status {
            self.shared
                .settle_quiet_reattach(id, stored.attempt.as_str());
        }
        if unrecorded && node.machine().is_none() {
            let inherited = self
                .shared
                .terminals
                .program_pid(&spawned.id)
                .and_then(crate::guard::inherited_socket);
            if inherited.is_some() {
                self.save_current_owner(id, inherited).await;
            }
        }
        tokio::spawn(watch(
            Arc::clone(&self.shared),
            id.to_owned(),
            stored.attempt,
            spawned.events,
        ));
        true
    }
}

fn holds_no_live_run(slot: Option<&Slot>) -> bool {
    match slot {
        None => true,
        Some(Slot::Running(run)) => run.ended() && !run.closing(),
        Some(_) => false,
    }
}

impl Shared {
    fn settle_quiet_reattach(self: &Arc<Self>, id: &str, attempt: &str) {
        let (shared, id, attempt) = (Arc::clone(self), id.to_owned(), attempt.to_owned());
        tokio::spawn(async move {
            tokio::time::sleep(shared.events.channel_deadline).await;
            shared
                .on_state(here!(), move |state| state.settle_reattached(&id, &attempt))
                .await;
        });
    }

    fn owner_file(&self, id: &str) -> PathBuf {
        self.rail_view
            .data_dir
            .join("owners")
            .join(format!("{id}.json"))
    }

    pub(super) fn save_input_started(&self, id: &str, attempt: &str) -> Result<(), RpcError> {
        self.update_owner(id, attempt, |stored| {
            !std::mem::replace(&mut stored.input_started, true)
        })
    }

    pub(super) fn owner_input_started(&self, id: &str) -> bool {
        std::fs::read(self.owner_file(id))
            .ok()
            .and_then(|body| serde_json::from_slice::<Stored>(&body).ok())
            .is_some_and(|stored| stored.input_started)
    }

    pub(super) fn save_status(
        &self,
        id: &str,
        attempt: &str,
        status: &Status,
    ) -> Result<(), RpcError> {
        self.update_owner(id, attempt, |stored| {
            stored.status.as_ref() != Some(status) && {
                stored.status = Some(status.clone());
                true
            }
        })
    }

    pub(super) fn save_channel(
        &self,
        id: &str,
        attempt: &str,
        channel: Channel,
    ) -> Result<(), RpcError> {
        self.update_owner(id, attempt, |stored| {
            stored.channel != Some(channel) && {
                stored.channel = Some(channel);
                true
            }
        })
    }

    pub(super) fn save_background(
        &self,
        id: &str,
        attempt: &str,
        background: Option<claude_code::background::Retained>,
    ) -> Result<(), RpcError> {
        self.update_owner(id, attempt, |stored| {
            stored.background != background && {
                stored.background = background;
                true
            }
        })
    }

    fn update_owner(
        &self,
        id: &str,
        attempt: &str,
        change: impl FnOnce(&mut Stored) -> bool,
    ) -> Result<(), RpcError> {
        let path = self.owner_file(id);
        #[cfg(test)]
        if let Some(hook) = self.events.later.owner_write.lock().unwrap().clone() {
            hook();
        }
        let _write = self
            .events
            .later
            .owners
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let body = match std::fs::read(&path) {
            Ok(body) => body,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(error) => return Err(RpcError::internal(error)),
        };
        let mut stored: Stored = serde_json::from_slice(&body).map_err(RpcError::internal)?;
        if stored.attempt != attempt || !change(&mut stored) {
            return Ok(());
        }
        stored.write(&path)
    }
}

impl crate::core::State<'_> {
    fn settle_reattached(&self, id: &str, attempt: &str) {
        let shared = self.shared();
        let mut runs = self.runs();
        let Some(agent) = runs.agent_mut(id) else {
            return;
        };
        let Slot::Running(run) = &mut agent.slot else {
            return;
        };
        let starting = run.attempt() == attempt
            && run
                .view()
                .status
                .as_ref()
                .is_some_and(|s| s.kind == Kind::Working && s.label == "starting");
        if !starting {
            return;
        }
        let idle = Status {
            kind: Kind::Idle,
            label: "idle".into(),
            since: (shared.clock)(),
            finished: run.view().finished.to_string(),
            waiting: None,
        };
        run.observe(Observation::Restored(idle.clone()));
        if let Err(error) = shared.publish_status(run, &mut agent.facts, id, &Actor::daemon(), idle)
        {
            log::warn!("agents: could not announce {id}'s Status: {error}");
        }
    }
}
