//! A12a: an Agent's Terminal owner record survives the Daemon, and a reopened `Agents` attaches
//! it again instead of reporting the Agent `done`. Attaching launches nothing and sends no input.
use super::*;

pub struct LostChild {
    pub id: String,
    pub name: String,
    pub path: PathBuf,
}

/// One Agent's record: the Attempt it belongs to, and the owner verified at attachment.
#[derive(serde::Serialize, serde::Deserialize)]
struct Stored {
    attempt: Ordinal,
    /// The core's id for the Agent's Terminal, and what a reattach needs besides it.
    core_id: String,
    cwd: String,
    cols: u16,
    rows: u16,
    program: String,
    #[serde(default)]
    input_started: bool,
    #[serde(default)]
    inbox: Option<PathBuf>,
    /// The socket the retained program's hooks and MCP inherited as `RUPD_SOCKET`.
    #[serde(default)]
    socket: Option<PathBuf>,
    /// DCL3c: the background work open when the Daemon last looked.
    #[serde(default)]
    background: Option<claude_code::background::Retained>,
    /// A12a: the Status last published for the Run, so a reopen starts from it.
    #[serde(default)]
    status: Option<Status>,
    /// UKR4: the Channel as last read, so a reopen keeps it.
    #[serde(default)]
    channel: Option<Channel>,
    #[serde(default)]
    draft: Option<terminal::Draft>,
}

impl Agents {
    /// Save the owner behind client Terminal `terminal_id` for Agent `id`'s current Attempt.
    /// A Terminal the client owns directly has no record, and reopening reports its Agent `done`.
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
            // A resume continues its conversation, so the input it already received stays.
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

    /// Attach every saved owner whose Agent, Attempt and core terminal still match, then every
    /// other program the core lists live for a Rail node (LP8753b), and return the Agents it kept.
    /// A record whose terminal the core lost, or whose program ended, is dropped and its Agent
    /// stays `done` (A8). Call once after `Agents::open`.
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
            let current = crate::rail::agent_id(id)
                .and_then(|id| self.shared.rail().node(id))
                .ok()
                .and_then(|node| node.attempt());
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

    /// MC52 at the Daemon's open: the core's live list for this Project is made to match its
    /// Agents, and the one live program left for each is answered. A core that cannot be reached
    /// leaves each Agent's start to read the list (MC53).
    async fn reconcile_core(&self) -> Vec<terminal::reconcile::Listed> {
        if self.forked {
            return Vec::new();
        }
        let ids: Vec<String> = match self.shared.rail().tree() {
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

    /// LP8753a: when Agent `id` has no live run, attach the program the core lists live for it
    /// as its run, and answer whether it did. Nothing launches, no input is typed and no
    /// acknowledgement is awaited, so no rollback can stop the program.
    pub(super) async fn attach_live(&self, id: &str) -> bool {
        if !holds_no_live_run(self.shared.runs().slot(id)) {
            return false;
        }
        let Ok(machine) = crate::rail::agent_id(id)
            .and_then(|id| self.shared.rail().node(id))
            .map(|node| node.machine())
        else {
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

    /// LP8753: attach `listed`, a program the core lists live, as its Agent's run at the
    /// program's labelled Attempt, from the owner record when that names the program, and save
    /// the record, so a later stream end (CR8718a) and the next open find it.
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

    /// UKR1, LP8753: the current run's Terminal is attached, so its owner record is saved.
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

    /// The sockets the kept owners' programs inherited as `RUPD_SOCKET` (S1, S3): the reopened
    /// Daemon also answers there, so their hooks and MCP reach the reopened Project unchanged.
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

    /// Attach the program `stored` names as Agent `id`'s run when `id` has no live run; the
    /// node's Attempt becomes the record's. Nothing launches and no input is typed.
    async fn reattach(&self, id: &str, stored: Stored) -> bool {
        let unrecorded = stored.socket.is_none();
        let (node, conversation) = {
            let rail = self.shared.rail();
            match (
                crate::rail::agent_id(id).and_then(|id| rail.node(id)),
                crate::rail::agent_id(id).and_then(|id| rail.conversation(id)),
            ) {
                (Ok(node), Ok(conversation)) => (node, conversation),
                _ => return false,
            }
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
        fold.observe(Observation::Finished(
            crate::rail_view::finished_of(&self.shared.rail(), id).unwrap_or_default(),
        ));
        if let Some(kept) = stored.background {
            fold.observe(Observation::Resumed(kept));
        }
        // LP8753c: the program is live, so a saved end is no Status of its run.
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
        let placed = {
            let mut rail = self.shared.rail();
            let mut runs = self.shared.runs();
            if !holds_no_live_run(runs.slot(id)) {
                false
            } else if crate::rail::agent_id(id)
                .and_then(|id| {
                    rail.set_attempt(id, &stored.attempt)?;
                    rail.attach_terminal(id, &spawned.id)
                })
                .is_ok()
            {
                runs.put(id, Slot::Running(run));
                // UKR4: the Channel read before the exit stands, with no deadline re-armed.
                if let (Some(channel), Some(agent)) = (stored.channel, runs.agent_mut(id)) {
                    agent.facts.channel = Some((stored.attempt.to_string(), channel));
                }
                true
            } else {
                false
            }
        };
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

/// LP8753: whether `slot` leaves its node with no live run: none, or a run that ended and is not
/// stopping.
fn holds_no_live_run(slot: Option<&Slot>) -> bool {
    match slot {
        None => true,
        Some(Slot::Running(run)) => run.ended() && !run.closing(),
        Some(_) => false,
    }
}

impl Shared {
    /// CR8718a: the stream of Agent `id`'s Terminal ended with no exit code. When the core's list
    /// still holds the Terminal live for this Attempt the program has not ended, so attach it again
    /// as `reattach_owners` does and answer the new Terminal's events; the row keeps its Status.
    /// `None` leaves the end to stand: a stop under way, a program the core no longer holds live,
    /// or a core that cannot be reached.
    pub(super) async fn reattach_after_end(
        &self,
        id: &str,
        attempt: &Ordinal,
    ) -> Option<tokio::sync::broadcast::Receiver<Arc<EventData>>> {
        {
            let runs = self.runs();
            let Some(Slot::Running(run)) = runs.slot(id) else {
                return None;
            };
            if run.ordinal() != attempt || run.ended() || run.end_foreseen() {
                return None;
            }
        }
        let stored: Stored =
            serde_json::from_slice(&std::fs::read(self.owner_file(id)).ok()?).ok()?;
        if stored.attempt != *attempt {
            return None;
        }
        let adopted = terminal::Adopted {
            cwd: stored.cwd,
            cols: stored.cols,
            rows: stored.rows,
            program: stored.program,
            machine: self
                .rail()
                .node(crate::rail::agent_id(id).ok()?)
                .ok()?
                .machine(),
            draft: stored.draft.unwrap_or(terminal::Draft::Unknown),
        };
        let spawned = self
            .terminals
            .reattach(&stored.core_id, adopted, None)
            .await
            .ok()?;
        let placed = {
            let mut rail = self.rail();
            let mut runs = self.runs();
            match runs.slot_mut(id) {
                Some(Slot::Running(run)) if run.ordinal() == attempt && !run.end_foreseen() => {
                    run.set_terminal_id(spawned.id.clone());
                    crate::rail::agent_id(id)
                        .and_then(|id| rail.attach_terminal(id, &spawned.id))
                        .is_ok()
                }
                _ => false,
            }
        };
        placed.then_some(spawned.events)
    }

    /// A8473k, A8473l: a reattached run with no saved or a saved `starting` Status has no start ack to wait for, so after
    /// `channel_deadline` a Status still `starting` is `idle` and a `pending` Channel is `missing`.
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

    /// Keep admission beside the verified owner, fenced to its original Attempt.
    pub(super) fn save_input_started(&self, id: &str, attempt: &str) -> Result<(), RpcError> {
        self.update_owner(id, attempt, |stored| {
            !std::mem::replace(&mut stored.input_started, true)
        })
    }

    /// U6260b: whether the conversation `id` resumes already received the user's input, per its
    /// owner record, whichever Attempt wrote it. No record, or an unreadable one, says no.
    pub(super) fn owner_input_started(&self, id: &str) -> bool {
        std::fs::read(self.owner_file(id))
            .ok()
            .and_then(|body| serde_json::from_slice::<Stored>(&body).ok())
            .is_some_and(|stored| stored.input_started)
    }

    /// A12a: keep the Status last published beside the verified owner, fenced to its Attempt.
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

    /// UKR4: keep the Channel beside the verified owner, fenced to its Attempt.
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

    /// DCL3c: keep the open background work beside the verified owner, fenced to its Attempt.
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

    /// Rewrite the owner record of `id` when `change` reports a change; no record, or one of
    /// another Attempt, stays as it is.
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
