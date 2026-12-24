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
    pub(super) fn save_owner(
        &self,
        id: &str,
        terminal_id: &str,
        inherited: Option<PathBuf>,
    ) -> Result<(), RpcError> {
        let Some((core_id, adopted)) = self.shared.terminals.core_record(terminal_id)? else {
            return Ok(());
        };
        let Some(attempt) = self
            .shared
            .rail()
            .node(crate::rail::agent_id(id)?)?
            .attempt()
        else {
            return Ok(());
        };
        let (status, channel, background) = {
            let runs = self.shared.runs();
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
        let file = self.shared.owner_file(id);
        let socket = match std::fs::read(&file)
            .ok()
            .and_then(|body| serde_json::from_slice::<Stored>(&body).ok())
        {
            Some(kept) if kept.core_id == core_id && kept.socket.is_some() => kept.socket,
            _ => inherited,
        };
        let body = serde_json::to_vec(&Stored {
            attempt,
            core_id,
            cwd: adopted.cwd,
            cols: adopted.cols,
            rows: adopted.rows,
            program: adopted.program,
            input_started: self.input_started(id),
            inbox: Some(self.launcher.socket_path(id).map_err(RpcError::internal)?),
            socket,
            background,
            status,
            channel,
            draft: Some(adopted.draft),
        })
        .map_err(RpcError::internal)?;
        let dir = file
            .parent()
            .ok_or_else(|| RpcError::internal("owners file has no directory"))?;
        std::fs::create_dir_all(dir).map_err(RpcError::internal)?;
        std::fs::write(file, body).map_err(RpcError::internal)
    }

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
                .on_core(here!(), move |shared| {
                    crate::rail::agent_id(&wire)
                        .and_then(|id| shared.rail().node(id))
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
        for listed in self.reconcile_core().await {
            if !kept.contains(&listed.agent) {
                let id = listed.agent.clone();
                if self.attach_listed(listed).await {
                    kept.push(id);
                }
            }
        }
        for (id, path) in &records {
            if !kept.contains(id) {
                let _ = std::fs::remove_file(path);
                self.shared.keep_lost(id);
            }
        }
        self.shared.rearm_first_prompt_bounds();
        self.shared.resume_order_retries();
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

    async fn reconcile_core(&self) -> Vec<terminal::reconcile::Listed> {
        if self.forked {
            return Vec::new();
        }
        let ids: Vec<String> = match self
            .shared
            .on_core(here!(), |shared| shared.rail().tree())
            .await
        {
            Ok(nodes) => nodes.into_iter().map(|node| node.base.id).collect(),
            Err(_) => return Vec::new(),
        };
        let project = self.project_dir().to_string_lossy().into_owned();
        self.shared
            .terminals
            .reconcile_at_open(&project, &ids)
            .await
            .map(|(_, live)| live)
            .unwrap_or_default()
    }

    pub(super) async fn attach_live(&self, id: &str) -> bool {
        let wire = id.to_owned();
        let machine = self
            .shared
            .on_core(here!(), move |shared| {
                if !holds_no_live_run(shared.runs().slot(&wire)) {
                    return None;
                }
                crate::rail::agent_id(&wire)
                    .and_then(|id| shared.rail().node(id))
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
            inbox: self.launcher.socket_path(id).ok(),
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
        self.save_current_owner(id, socket);
        true
    }

    pub(super) fn save_current_owner(&self, id: &str, inherited: Option<PathBuf>) {
        let terminal = match self.shared.runs().slot(id) {
            Some(Slot::Running(run)) => run.terminal_id().to_owned(),
            _ => return,
        };
        if let Err(error) = self.save_owner(id, &terminal, inherited) {
            log::warn!("agents: could not save {id}'s owner: {error}");
        }
    }

    pub async fn save_drafts(&self) {
        let mut saved = self.drafts();
        loop {
            self.shared.terminals.draft_moved().await;
            let now = self.drafts();
            for (id, terminal, draft) in &now {
                let was = saved
                    .iter()
                    .find(|(_, t, _)| t == terminal)
                    .map_or(terminal::Draft::Clear, |(_, _, was)| *was);
                if was != *draft {
                    self.save_current_owner(id, None);
                }
            }
            saved = now;
        }
    }

    pub fn clear_draft(&self, id: &str) {
        let terminal = match self.shared.runs().slot(id) {
            Some(Slot::Running(run)) => run.terminal_id().to_owned(),
            _ => return,
        };
        self.shared.terminals.clear_draft(&terminal);
    }

    fn drafts(&self) -> Vec<(String, String, terminal::Draft)> {
        let terminals: Vec<(String, String)> = self
            .shared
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
                let draft = self.shared.terminals.draft(&terminal)?;
                Some((id, terminal, draft))
            })
            .collect()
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
            .on_core(here!(), move |shared| {
                let rail = shared.rail();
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
        let wire = id.to_owned();
        let finished = self
            .shared
            .on_core(here!(), move |shared| {
                crate::rail_view::finished_of(&shared.rail(), &wire).unwrap_or_default()
            })
            .await;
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
            stored.input_started,
        );
        let (wire, placed_attempt, terminal, channel) = (
            id.to_owned(),
            stored.attempt.clone(),
            spawned.id.clone(),
            stored.channel,
        );
        let placed = self
            .shared
            .on_core(here!(), move |shared| {
                let mut rail = shared.rail();
                let mut runs = shared.runs();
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
                self.save_current_owner(id, inherited);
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
    pub(super) async fn reattach_after_end(
        self: &Arc<Self>,
        id: &str,
        attempt: &Ordinal,
    ) -> Option<tokio::sync::broadcast::Receiver<Arc<EventData>>> {
        let (wire, expected) = (id.to_owned(), attempt.clone());
        let live = self
            .on_core(here!(), move |shared| {
                let runs = shared.runs();
                let Some(Slot::Running(run)) = runs.slot(&wire) else {
                    return false;
                };
                run.ordinal() == &expected && !run.ended() && !run.end_foreseen()
            })
            .await;
        if !live {
            return None;
        }
        let stored: Stored =
            serde_json::from_slice(&std::fs::read(self.owner_file(id)).ok()?).ok()?;
        if stored.attempt != *attempt {
            return None;
        }
        let agent = crate::rail::agent_id(id).ok()?;
        let machine = self
            .on_core(here!(), move |shared| shared.rail().node(agent))
            .await
            .ok()?
            .machine();
        let adopted = terminal::Adopted {
            cwd: stored.cwd,
            cols: stored.cols,
            rows: stored.rows,
            program: stored.program,
            machine,
            draft: stored.draft.unwrap_or(terminal::Draft::Unknown),
        };
        let spawned = self
            .terminals
            .reattach(&stored.core_id, adopted, None)
            .await
            .ok()?;
        let (wire, expected, terminal) = (id.to_owned(), attempt.clone(), spawned.id.clone());
        let placed = self
            .on_core(here!(), move |shared| {
                let mut rail = shared.rail();
                let mut runs = shared.runs();
                match runs.slot_mut(&wire) {
                    Some(Slot::Running(run))
                        if run.ordinal() == &expected && !run.end_foreseen() =>
                    {
                        run.set_terminal_id(terminal.clone());
                        rail.attach_terminal(agent, &terminal).is_ok()
                    }
                    _ => false,
                }
            })
            .await;
        placed.then_some(spawned.events)
    }

    fn settle_quiet_reattach(self: &Arc<Self>, id: &str, attempt: &str) {
        let (shared, id, attempt) = (Arc::clone(self), id.to_owned(), attempt.to_owned());
        tokio::spawn(async move {
            tokio::time::sleep(shared.events.channel_deadline).await;
            shared.set_channel(Actor::daemon(), &id, &attempt, Channel::Missing);
            let mut runs = shared.runs();
            let Some(agent) = runs.agent_mut(&id) else {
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
            if let Err(error) =
                shared.publish_status(run, &mut agent.facts, &id, &Actor::daemon(), idle)
            {
                log::warn!("agents: could not announce {id}'s Status: {error}");
            }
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
        let mut file = tempfile::NamedTempFile::new_in(
            path.parent()
                .ok_or_else(|| RpcError::internal("owners file has no directory"))?,
        )
        .map_err(RpcError::internal)?;
        serde_json::to_writer(&mut file, &stored).map_err(RpcError::internal)?;
        file.persist(&path).map_err(RpcError::internal)?;
        Ok(())
    }
}
