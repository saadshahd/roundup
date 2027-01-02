use super::*;
use crate::field::Field;

mod gates;
pub(crate) mod guest;
const TERMINAL_ID_METHODS: [&str; 4] = [
    "terminal.search",
    "terminal.read",
    "terminal.screen",
    "terminal.snapshot",
];

fn explain_missing_terminal_id(method: &str, mut error: RpcError) -> RpcError {
    if TERMINAL_ID_METHODS.contains(&method)
        && error.code == code::INVALID_PARAMS
        && error.message.contains("missing field `id`")
        && !error.message.contains("`rail.tree`")
    {
        error.message = format!(
            "{}; `id` is the `terminal_id` of the Agent's node in `rail.tree`, not an Agent id or name; pass that",
            error.message
        );
    }
    error
}

fn is_bare_number(name: &str) -> bool {
    !name.is_empty() && name.chars().all(|c| c.is_ascii_digit())
}

fn explain_numbered_pad(pad_read: Option<&str>, mut error: RpcError) -> RpcError {
    if error.code == code::NOT_FOUND && pad_read.is_some_and(is_bare_number) {
        error.message = format!(
            "{}; a Pad is read by its name, a Todo by `todo_get`, a Terminal by `terminal_screen`",
            error.message
        );
    }
    error
}

#[cfg(test)]
mod guest_tests;
pub(crate) mod marks;
pub(crate) mod policy;
mod prompt_queue;
pub(crate) mod unspooled;

use policy::{Actor as Caller, After, Entry, Gate, Policy, policy, refused_while_stopping};

pub(crate) fn require_attested(gate: Gate, conn: &Conn) -> Result<(), RpcError> {
    if gate == Gate::Attested && !conn.attested {
        return Err(RpcError::forbidden("not attested"));
    }
    Ok(())
}

#[derive(serde::Deserialize)]
pub(crate) struct OwnerOnly {
    pub(crate) owner: Option<Actor>,
}

#[derive(serde::Deserialize)]
pub(crate) struct HomeOnly {
    pub(crate) home: Option<String>,
}

enum Report {
    Ack(Value),
    Applied(Result<Value, RpcError>),
}

impl Daemon {
    pub(crate) async fn dispatch(
        &self,
        conn: &mut Conn,
        line: &str,
        actor: Option<Actor>,
    ) -> Option<Frame> {
        let Ok(request) = serde_json::from_str::<Value>(line) else {
            return Some(
                failure(
                    &Value::Null,
                    &RpcError::new(code::PARSE_ERROR, "parse error"),
                )
                .into(),
            );
        };
        self.dispatch_parsed(conn, request, actor).await
    }

    fn stamped(conn: &Conn, frame: Option<Frame>) -> Option<Frame> {
        let frame = frame?;
        if conn.peer_key.is_none() {
            return Some(frame);
        }
        match frame.into_value() {
            Ok(Value::Object(mut answer)) => {
                answer.insert("at".into(), provenance::now_ms().into());
                Some(Frame::Value(Value::Object(answer)))
            }
            Ok(other) => Some(Frame::Value(other)),
            Err(_) => None,
        }
    }

    pub(crate) async fn dispatch_parsed(
        &self,
        conn: &mut Conn,
        request: Value,
        actor: Option<Actor>,
    ) -> Option<Frame> {
        let frame = self.dispatch_unstamped(conn, request, actor).await;
        Self::stamped(conn, frame)
    }

    async fn dispatch_unstamped(
        &self,
        conn: &mut Conn,
        mut request: Value,
        actor: Option<Actor>,
    ) -> Option<Frame> {
        let id = request.get("id").cloned();
        let params = request
            .get_mut("params")
            .map(Value::take)
            .unwrap_or(Value::Null);
        let method = request.field("method").as_str().unwrap_or_default();
        let deadline = request.get("deadline").and_then(Value::as_i64);
        if deadline.is_some_and(|by| provenance::now_ms() > by) {
            let late = RpcError::new(
                code::CONFLICT,
                format!("{method} arrived after its deadline and was not run"),
            );
            return Some(Self::envelope(id?, Err(late)));
        }
        if conn.guest.is_some() {
            let outcome = self.guest_answer(conn, method, params).await;
            return Some(Self::envelope(id?, outcome));
        }
        if conn.peer_key.is_some() && !policy::open_to_unjoined(method) {
            let outcome = Err(RpcError::method_not_found(method));
            return Some(Self::envelope(id?, outcome));
        }
        let row = policy(method);
        let input = (!method.starts_with("feedback.")
            && (conn.actor.kind == ActorKind::Agent
                || actor
                    .as_ref()
                    .is_some_and(|who| who.kind == ActorKind::Agent)))
        .then(|| agents::call_input(&params));
        let pad_read = policy::read_pad_name(method, &params);
        let named_pad = policy::named_pad(method, &params);
        let create_pad = policy::create_pad_name(method, &params);
        let agent_refs = policy::agent_refs(method, &params);
        let read_terminal = TERMINAL_ID_METHODS
            .contains(&method)
            .then(|| params.get("id").and_then(Value::as_str).map(str::to_owned))
            .flatten();
        let counted = row.is_some();
        let work = Box::pin(self.answer(conn, row, actor, method, params));
        let outcome = if counted {
            rpc::busy::method_scope(method, work).await
        } else {
            work.await
        };
        let outcome = outcome
            .map_err(|err| explain_missing_terminal_id(method, err))
            .map_err(|err| explain_numbered_pad(pad_read.as_deref(), err));
        let outcome = self
            .name_agent_in_pad_error(&conn.actor, named_pad.as_deref(), outcome)
            .await;
        let (outcome, existing_pad) = match (outcome, &create_pad) {
            (Err(err), Some(name)) => {
                let (err, exists) =
                    crate::create_conflict::judge_create_conflict(&*self.pads, name, err);
                (Err(err), exists)
            }
            (outcome, _) => (outcome, false),
        };
        let removed_agent = match &outcome {
            Err(err) if err.code == code::NOT_FOUND => {
                let mut removed = false;
                for text in &agent_refs {
                    removed = removed || self.agents.names_removed_agent(text).await;
                }
                removed
            }
            _ => false,
        };
        let agent_id_read = match (&outcome, read_terminal.as_deref()) {
            (Err(err), Some(id)) if err.code == code::NOT_FOUND => {
                self.agents.names_agent_on_rail(id).await
                    || (is_bare_number(id) && self.agents.names_removed_agent(id).await)
            }
            _ => false,
        };
        if let (Err(err), Some(input)) = (&outcome, input)
            && conn.actor.kind == ActorKind::Agent
            && self.automatic_reports()
            && !refused_while_stopping(method, err)
            && !removed_agent
            && !agent_id_read
            && !existing_pad
            && !(err.code == code::NOT_FOUND
                && read_terminal
                    .as_deref()
                    .is_some_and(|id| self.terminals.was_removed(id)))
            && !(err.code == code::NOT_FOUND
                && pad_read.as_deref().is_some_and(|name| {
                    is_bare_number(name) || self.pads.was_deleted(name).unwrap_or(false)
                }))
        {
            let recorded = self
                .agents
                .record_failed_call(&conn.actor.id, method, err, &input)
                .await;
            if matches!(recorded, Ok(false)) {
                let agents = Arc::clone(&self.agents);
                let (agent, tool, failure) =
                    (conn.actor.id.clone(), method.to_owned(), err.clone());
                tokio::spawn(async move {
                    agents
                        .record_failed_call_when_free(&agent, &tool, &failure, &input)
                        .await
                });
            }
        }
        Some(Self::envelope(id?, outcome))
    }

    fn envelope(id: Value, outcome: Result<rpc::Reply, RpcError>) -> Frame {
        match outcome {
            Ok(rpc::Reply::Value(result)) => {
                let mut envelope = serde_json::Map::new();
                envelope.insert("jsonrpc".into(), Value::String("2.0".into()));
                envelope.insert("id".into(), id);
                envelope.insert("result".into(), result);
                Frame::Value(Value::Object(envelope))
            }
            Ok(rpc::Reply::Json(result)) => Frame::Json(format!(
                r#"{{"jsonrpc":"2.0","id":{id},"result":{result}}}"#
            )),
            Err(err) => failure(&id, &err).into(),
        }
    }

    async fn answer(
        &self,
        conn: &mut Conn,
        row: Option<&'static Policy>,
        actor: Option<Actor>,
        method: &str,
        mut params: Value,
    ) -> Result<rpc::Reply, RpcError> {
        self.default_project(method, &mut params);
        match row {
            None => Err(RpcError::method_not_found(method)),
            Some(row) => {
                match row.actor {
                    Caller::TerminalWriter => {
                        let actor = actor.unwrap_or_else(|| self.terminal_writer(conn));
                        if actor.kind == ActorKind::Agent {
                            conn.actor = actor;
                        }
                    }
                    Caller::Caller => {
                        conn.actor = actor.unwrap_or_else(|| self.action_actor(conn));
                    }
                    Caller::Connection => {}
                }
                match row.entry {
                    Entry::Rail => self.rail_reply().await,
                    Entry::Ping => {
                        self.agents.unlocked().await;
                        Ok(rpc::Reply::Json(builtin::ping_json(self)))
                    }
                    Entry::Routed => {
                        if row.after == After::AgentSignal {
                            self.watch_quota(&params).await;
                        }
                        let routed = match self.report_once(conn, method, params).await {
                            Ok(Report::Ack(ack)) => Ok(ack),
                            Ok(Report::Applied(routed)) => routed,
                            Err(err) => Err(err),
                        };
                        if row.after == After::AgentSignal {
                            self.rail_told.recheck.notify_one();
                        }
                        routed.map(rpc::Reply::Value)
                    }
                }
            }
        }
    }

    async fn report_once(
        &self,
        conn: &mut Conn,
        method: &str,
        params: Value,
    ) -> Result<Report, RpcError> {
        let Some(report) = Some(method)
            .filter(|m| *m == "agent.signal")
            .and_then(|_| params.get("report"))
            .and_then(Value::as_str)
            .map(str::to_owned)
        else {
            return Ok(Report::Applied(self.route(conn, method, params).await));
        };
        let malformed = || {
            RpcError::new(
                rpc::code::INVALID_PARAMS,
                "report must be <agent>:<seq>, seq from 1",
            )
        };
        let (agent, seq) = report.rsplit_once(':').ok_or_else(malformed)?;
        if let Some(after) = seq.strip_suffix('+') {
            let after = after.parse().map_err(|_| malformed())?;
            self.keep_unspooled(agent, after, conn.actor.clone(), params);
            return Ok(Report::Ack(serde_json::json!({ "ack": report })));
        }
        let seq = seq.parse().ok().filter(|n| *n > 0).ok_or_else(malformed)?;
        let live = self.reports.of(agent);
        let mut mark = live.lock().await;
        let reply = if seq <= self.last_applied(&mut mark, agent).await? {
            Report::Ack(serde_json::json!({ "ack": report }))
        } else {
            self.apply_unspooled(agent, seq).await?;
            let routed = self.route(conn, method, params).await;
            if routed.is_err() {
                return Ok(Report::Applied(routed));
            }
            (mark.seq, mark.unsaved) = (Some(seq), true);
            Report::Applied(routed)
        };
        if let (true, Some(last)) = (mark.unsaved, mark.seq) {
            let who = agent.to_owned();
            mark.with_db(self.data_dir.join("project.db"), move |db| {
                crate::data::write_mark(db, &who, last)
            })
            .await
            .map_err(RpcError::internal)?;
            mark.unsaved = false;
        }
        Ok(reply)
    }

    async fn rail_reply(&self) -> Result<rpc::Reply, RpcError> {
        rpc::json(&self.presented_rail().await?)
    }

    pub(crate) async fn presented_rail(&self) -> Result<Vec<contracts::agent::RailNode>, RpcError> {
        let counts = match self.sender.get() {
            Some(messages) => messages.waiting_counts().await?,
            None => Default::default(),
        };
        let stalled = self.agents.stalled(crate::facts::STALL_MS);
        let mut nodes = self.rail.tree()?;
        let undelivered = self.agents.undelivered_prompts();
        let mut waits = self.agents.resume_waits().await;
        for node in &mut nodes {
            let wait = waits.remove(&node.base.id);
            let cause = undelivered.get(&node.base.id).cloned();
            if let Some(door) = node.door_mut() {
                door.resume = wait;
                door.undelivered = cause;
            }
        }
        crate::workstream_state::present(
            &mut nodes,
            &counts,
            &stalled,
            self.sender.get(),
            &self.rail_told.knocks.lock(),
        );
        let takes_notes = self.extensions.takes_notes(self);
        for node in &mut nodes {
            if let contracts::agent::Role::Agent(agent) = &mut node.role
                && agent.place.is_some()
            {
                agent.takes_notes = Some(takes_notes);
                if node.base.parent.is_none()
                    && let Some(link) = self.agents.ci_link_of(&node.base.id).await?
                    && let Some(dir) = link.dir
                {
                    self.extensions.placed_if_new(&node.base.id, &dir);
                }
            }
        }
        Ok(self.extensions.on_rail(nodes))
    }

    pub(crate) async fn route_inner(
        &self,
        conn: &mut Conn,
        method: &str,
        mut params: Value,
    ) -> Result<Value, RpcError> {
        let row = policy(method).ok_or_else(|| RpcError::method_not_found(method))?;
        let namespace = method.split('.').next().unwrap_or_default();
        if conn.actor.kind == ActorKind::Agent
            && let Some(messages) = self.sender.get()
        {
            messages.door_acted(&conn.actor.id, method, &params);
        }
        if row.observed {
            self.before_prompt_effect(&conn.actor, method).await?;
        }
        if row.gate == Gate::UserOnly && conn.actor.kind != ActorKind::User {
            return Err(RpcError::forbidden("only the user may call this"));
        }
        require_attested(row.gate, conn)?;
        if row.entry == Entry::Rail {
            return rpc::reply(&self.presented_rail().await?);
        }
        let owner = contracts::methods::owner_namespace(method).unwrap_or(namespace);
        if owner == "daemon" {
            return contracts::daemon_methods!(
                rpc::dispatch_methods,
                Daemon,
                self,
                conn,
                method,
                params
            );
        }
        if row.gate == Gate::RefTarget {
            self.require_ref_target(&params)?;
        }
        let module = self
            .modules
            .get(owner)
            .ok_or_else(|| RpcError::method_not_found(method))?;
        match row.gate {
            Gate::Workstream => self.require_workstream(&params).await?,
            Gate::OwnWorkstream => {
                if conn.actor.kind == ActorKind::Agent {
                    params = self.board_home_of(&conn.actor, params).await?;
                }
                self.require_workstream(&params).await?;
            }
            Gate::Owner => self.require_owner(&params).await?,
            Gate::UserOrAsker => self.require_user_or_asker(&conn.actor, &params)?,
            Gate::Terminal | Gate::ChildRead => {
                if params.get("id").is_some() {
                    let named: contracts::terminal::TerminalId = rpc::params(params.clone())?;
                    if let Some(id) = params.get_mut("id") {
                        *id = Value::String(named.id);
                    }
                }
                if row.gate == Gate::ChildRead
                    && let Some(id) = params.get("id").and_then(|v| v.as_str())
                    && self.terminals.owner(id).is_none()
                {
                    return Err(self.agents.not_a_terminal(&conn.actor, id).await);
                }
                if policy::closes_terminal(method)
                    && let Some(id) = params.get("id").and_then(|v| v.as_str())
                {
                    self.agents.guard_terminal_close(id).await?;
                }
                self.guard_terminal_read(&conn.actor, row.gate == Gate::ChildRead, &params)
                    .await?;
            }
            Gate::Show => {
                self.guard_terminal(&conn.actor, false, &params, true)
                    .await?;
            }
            Gate::Open => self.guard_terminal_open(&conn.actor, &params).await?,
            Gate::TerminalResize => {
                self.guard_terminal(&conn.actor, false, &params, true)
                    .await?;
                if conn.actor.kind == ActorKind::User
                    && let Some(phone) = self.phone.get()
                {
                    let size: contracts::terminal::ResizeParams = rpc::params(params)?;
                    let remembered = terminal::window(size.cols, size.rows)?;
                    phone.app_resized(&size.id, size.cols, size.rows).await?;
                    self.terminals.remember_size(remembered);
                    return rpc::reply(&());
                }
            }
            Gate::TerminalWrite => {
                self.guard_terminal_read(&conn.actor, false, &params)
                    .await?;
                let write: contracts::terminal::WriteParams = rpc::params(params)?;
                if conn.actor.kind == ActorKind::User
                    && let Some(phone) = self.phone.get()
                {
                    phone.app_typed(&write.id).await;
                }
                use base64::Engine;
                let bytes = base64::engine::general_purpose::STANDARD
                    .decode(&write.data)
                    .map_err(|err| {
                        RpcError::new(code::INVALID_PARAMS, format!("data is not base64: {err}"))
                    })?;
                self.agents
                    .write_terminal(&conn.actor, &write.id, bytes)
                    .await?;
                return rpc::reply(&());
            }
            Gate::RemoveSelection => {
                let outcome = self
                    .remove_selection(&conn.actor, rpc::params(params)?)
                    .await;
                if let Ok(removal) = &outcome {
                    for item in removal
                        .get("removed")
                        .and_then(Value::as_array)
                        .into_iter()
                        .flatten()
                        .filter_map(|item| item.get("id").and_then(Value::as_str))
                    {
                        self.extensions.released(item);
                    }
                }
                return outcome;
            }
            Gate::RailRemove => {
                let removal: contracts::agent::RemoveParams = rpc::params(params.clone())?;
                if removal.operation.is_some() {
                    return self.remove_reversible(&conn.actor, removal).await;
                }
                let NodeId { id } = rpc::params(params.clone())?;
                if self
                    .rail()
                    .await?
                    .iter()
                    .any(|n| n.id == id && n.kind() == contracts::agent::NodeKind::Workstream)
                {
                    return self.remove_workstream(&conn.actor, &id).await;
                }
            }
            Gate::SetVisibility => {
                let p: contracts::agent::SetVisibilityParams = rpc::params(params.clone())?;
                let nodes = self.rail().await?;
                let node = nodes
                    .iter()
                    .find(|n| n.id == p.id)
                    .ok_or_else(|| RpcError::new(code::NOT_FOUND, "Agent not found"))?;
                if node.kind() != contracts::agent::NodeKind::Agent
                    || (conn.actor.kind == ActorKind::Agent
                        && (node.parent.as_deref() != Some(&conn.actor.id)
                            || !nodes.iter().any(|n| {
                                n.id == conn.actor.id
                                    && n.kind() == contracts::agent::NodeKind::Workstream
                            })))
                {
                    return Err(RpcError::forbidden(
                        "only a Door may choose visibility for its direct Agent children",
                    ));
                }
            }
            Gate::Spawn => self.guard_spawn(conn, &params)?,
            Gate::None | Gate::UserOnly | Gate::Attested | Gate::RefTarget => {}
        }
        let note_run = if row.after == After::MessageSend {
            self.ci_note_run(&params).await?
        } else {
            None
        };
        if let Some(first) = self.resent_after_restart(conn, row.after, &params).await? {
            return first;
        }
        self.extensions.refuse_group_edit(method, &params)?;
        let ctx = self.ctx(conn.actor.clone());
        if row.after == After::PromptQueue
            && params.get("id").and_then(Value::as_str).is_some_and(|id| {
                self.agents.is_working(id)
                    || (crate::hot::above(self.observers.hot_cpu).is_some()
                        && self.agents.live_agents().contains(id))
            })
        {
            return self.queue_prompt(conn, &params).await;
        }
        if row.after == After::PromptQueue
            && let Some(first) = self.unreceipted_prompt(conn, &params).await?
        {
            return Self::typed_waiting(first);
        }
        let links_pr = policy::links_pr(method, &params);
        if row.after == After::PromptQueue {
            self.record_typed_prompt(conn, &params).await?;
        }
        let reread = match row.after {
            After::MessageSend => note_run.is_some(),
            After::PromptQueue | After::Spawn | After::PadPick => true,
            _ => false,
        };
        let moved = policy::leaves_group(method)
            .then(|| params.get("id").and_then(Value::as_str).map(str::to_owned))
            .flatten();
        let (sent, params) = if reread {
            (params.clone(), params)
        } else {
            (params, Value::Null)
        };
        let outcome =
            agents::with_attestation(conn.attested, module.call(&ctx, method, sent)).await;
        if links_pr && outcome.is_ok() {
            self.pr_watches.recheck();
        }
        if let (Some(run_key), Ok(_)) = (&note_run, &outcome) {
            let body = params
                .get("body")
                .and_then(Value::as_str)
                .unwrap_or_default();
            crate::ci_notes::push(&self.project, run_key, body).await?;
        }
        if let (Some(id), Ok(_)) = (&moved, &outcome) {
            self.extensions.released(id);
        }
        match row.after {
            After::PromptQueue
                if let Err(refused) = &outcome
                    && refused.code == code::NOT_ACCEPTED
                    && refused
                        .message
                        .lines()
                        .next()
                        .is_some_and(|line| line.contains(agents::TYPED_NOTE)) =>
            {
                return self.hold_typed_prompt(conn, &params, refused).await;
            }
            After::PromptQueue if let Err(refused) = &outcome => {
                self.forget_typed_prompt(&conn.actor, &params);
                return self.queue_refused_prompt(conn, &params, refused).await;
            }
            After::PromptQueue => self.take_typed_prompt(&params).await,
            After::TodoCreate | After::PadCreate if conn.actor.kind == ActorKind::Agent => {
                return self
                    .home_in_workstream(row.after == After::PadCreate, &conn.actor, outcome?)
                    .await;
            }
            After::RailRemove if outcome.is_ok() => {
                self.reset_orphans().await?;
                return outcome;
            }
            After::Spawn if params.get("role").is_some_and(|role| role == "mode") => {
                return self.start_nested_mode(outcome?).await;
            }
            After::PadDelete if outcome.is_ok() => {
                self.publications.invalidate_revoked()?;
                self.bus
                    .emit(conn.actor.clone(), contracts::EventData::DeliverableChanged);
            }
            After::PadPick if outcome.is_ok() => {
                return self.deliver_pick(conn, &params, outcome?).await;
            }
            After::TodoNotice if outcome.is_ok() => {
                self.extensions.tell_notices(self).await;
            }
            _ => {}
        }
        outcome
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::{Engine, engine::general_purpose::STANDARD};
    use parking_lot::Mutex;

    #[test]
    fn z6395a_one_table_decides_which_methods_take_the_process_identity() {
        for method in [
            "terminal.catchUp",
            "todo.delete",
            "deliverable.get",
            "agent.spawn",
        ] {
            assert_eq!(policy(method).unwrap().actor, Caller::Caller, "{method}");
        }
        for method in ["daemon.ping", "rail.tree", "terminal.write"] {
            assert_ne!(policy(method).unwrap().actor, Caller::Caller, "{method}");
        }
    }

    #[derive(Clone, Default)]
    struct Input(Arc<Mutex<Vec<Vec<u8>>>>);
    impl io::Write for Input {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.0.lock().push(bytes.to_vec());
            Ok(bytes.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    fn fixture() -> (tempfile::TempDir, Daemon, Conn, Input) {
        let dir = tempfile::tempdir().unwrap();
        let input = Input::default();
        input.0.lock().reserve(4);
        let recorded = input.clone();
        let daemon = test_daemon_with_agents(dir.path(), |_: agents::Agents| {
            let bus = Bus::new();
            let terminals = Arc::new(
                terminal::Terminals::open(dir.path(), bus.clone())
                    .unwrap()
                    .with_test_input(recorded),
            );
            agents::Agents::open(
                dir.path(),
                dir.path(),
                bus,
                terminals,
                agents::Quiet::default().shared(),
            )
            .unwrap()
        })
        .unwrap();
        rusqlite::Connection::open(dir.path().join("project.db")).unwrap().execute_batch(
            "INSERT INTO nodes(id,kind,name,ord) VALUES(1,'agent','Writer',0),(2,'agent','Other',1);"
        ).unwrap();
        assert_eq!(daemon.terminals.open_read_only("1", 80, 24).unwrap(), "1");
        let (events, _) = mpsc::unbounded_channel();
        let conn = Conn {
            attested: false,
            settings_granted: false,
            guest: None,
            actor: Actor::user(),
            peer: None,
            peer_key: None,
            events,
            output: None,
        };
        (dir, daemon, conn, input)
    }
    fn actor(id: &str) -> Actor {
        Actor {
            kind: ActorKind::Agent,
            id: id.into(),
            parent: None,
        }
    }
    fn request(params: Value) -> Value {
        json!({"jsonrpc":"2.0", "id":7, "method":"terminal.write", "params":params})
    }

    #[test]
    fn r5638c_dispatch_consumes_large_write_without_payload_clones() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let (_dir, daemon, mut conn, input) = fixture();
        let bytes: Vec<u8> = (0..786432).map(|n| n as u8).collect();
        let encoded = STANDARD.encode(&bytes);
        assert_eq!(encoded.len(), 1048576);
        let new_request = request(json!({"id":"1", "data":encoded}));
        let old_request = new_request.clone();
        let old_actor = actor("1");
        let new_actor = old_actor.clone();
        rt.block_on(daemon.dispatch(&mut conn, r#"{"id":0,"method":"daemon.ping"}"#, None));
        rt.block_on(async {
            tokio::task::yield_now().await;
            tokio::task::yield_now().await;
        });
        let (mut old_reply, mut new_reply) = (None, None);
        let before = allocation_counter::measure(|| {
            let params = old_request["params"].clone();
            let mut copied = old_request;
            copied["params"] = params.clone();
            std::hint::black_box(params);
            old_reply = rt.block_on(daemon.dispatch_parsed(&mut conn, copied, Some(old_actor)));
        });
        assert_eq!(input.0.lock().len(), 1);
        let after = allocation_counter::measure(|| {
            new_reply =
                rt.block_on(daemon.dispatch_parsed(&mut conn, new_request, Some(new_actor)));
        });
        let reply = new_reply.unwrap().into_value().unwrap();
        assert_eq!(reply, json!({"jsonrpc":"2.0", "id":7, "result":null}));
        assert_eq!(old_reply.unwrap().into_value().unwrap(), reply);
        assert_eq!(input.0.lock().as_slice(), &[bytes.clone(), bytes]);
        log::warn!(
            "1 MiB encoded write allocated bytes: old={} new={}",
            before.bytes_total,
            after.bytes_total
        );
        assert!(before.bytes_total >= after.bytes_total + 2 * 1048576 - 4096);
        assert!(
            after.bytes_total < 2_000_000,
            "new dispatch still copies an encoded payload"
        );
    }

    #[tokio::test]
    async fn r5638d_resolved_agent_writes_as_that_agent() {
        let (_dir, daemon, mut conn, input) = fixture();
        let reply = daemon
            .dispatch_parsed(
                &mut conn,
                request(json!({"id":"1","data":"eA=="})),
                Some(actor("2")),
            )
            .await
            .unwrap()
            .into_value()
            .unwrap();
        assert_eq!(conn.actor, actor("2"));
        assert!(reply.get("error").is_none(), "{reply}");
        assert_eq!(input.0.lock().as_slice(), &[b"x".to_vec()]);
    }
    #[tokio::test]
    async fn r5638d_malformed_write_has_no_effect() {
        let (_dir, daemon, mut conn, input) = fixture();
        for params in [
            Value::Null,
            json!(false),
            json!(3),
            json!("params"),
            json!([]),
            json!({}),
            json!({"id":"1"}),
            json!({"data":"eA=="}),
            json!({"id":1,"data":"eA=="}),
            json!({"id":"1","data":3}),
            json!({"id":"1","data":"!"}),
        ] {
            let req = request(params);
            let reply = daemon
                .dispatch_parsed(&mut conn, req, Some(actor("1")))
                .await
                .unwrap()
                .into_value()
                .unwrap();
            assert_eq!(reply["error"]["code"], code::INVALID_PARAMS);
            assert!(input.0.lock().is_empty());
        }
    }
    #[tokio::test]
    async fn r5638d_absent_write_params_has_no_effect() {
        let (_dir, daemon, mut conn, input) = fixture();
        let reply = daemon
            .dispatch_parsed(
                &mut conn,
                json!({"id":7,"method":"terminal.write"}),
                Some(actor("1")),
            )
            .await
            .unwrap()
            .into_value()
            .unwrap();
        assert_eq!(reply["error"]["code"], code::INVALID_PARAMS);
        assert!(input.0.lock().is_empty());
    }
    #[tokio::test]
    async fn r5638d_unknown_terminal_has_no_effect() {
        let (_dir, daemon, mut conn, input) = fixture();
        for data in ["eA==", "!"] {
            let reply = daemon
                .dispatch_parsed(
                    &mut conn,
                    request(json!({"id":"999","data":data})),
                    Some(actor("1")),
                )
                .await
                .unwrap()
                .into_value()
                .unwrap();
            assert_eq!(reply["error"]["code"], code::NOT_FOUND);
            assert!(input.0.lock().is_empty());
        }
    }
    #[tokio::test]
    async fn r5638e_replies_preserve_arbitrary_ids() {
        let (_dir, daemon, mut conn, input) = fixture();
        for id in [
            Value::Null,
            json!(true),
            json!(false),
            json!(-17),
            json!(u64::MAX),
            json!(1.25),
            json!([1, "x"]),
            json!({"终\n\0":"\\\""}),
            json!("终\n\t\0\\\""),
        ] {
            for caller in ["1", "2"] {
                let mut req = request(json!({"id":"1","data":"eA=="}));
                req["id"] = id.clone();
                let line = daemon
                    .dispatch_parsed(&mut conn, req, Some(actor(caller)))
                    .await
                    .unwrap()
                    .into_line()
                    .unwrap();
                let reply: Value = serde_json::from_slice(&line).unwrap();
                assert_eq!(reply["id"], id);
                assert!(reply.get("result").is_some(), "{caller}");
            }
        }
        assert_eq!(input.0.lock().len(), 18);
        let parse = daemon
            .dispatch(&mut conn, "{", None)
            .await
            .unwrap()
            .into_value()
            .unwrap();
        assert_eq!(parse["id"], Value::Null);
        assert_eq!(parse["error"]["code"], code::PARSE_ERROR);
    }
    #[tokio::test]
    async fn r5638e_notifications_preserve_effects_without_replies() {
        let (_dir, daemon, mut conn, input) = fixture();
        for caller in ["1", "2"] {
            let mut req = request(json!({"id":"1","data":"eA=="}));
            req.as_object_mut().unwrap().remove("id");
            assert!(
                daemon
                    .dispatch_parsed(&mut conn, req, Some(actor(caller)))
                    .await
                    .is_none()
            );
        }
        assert_eq!(input.0.lock().as_slice(), &[b"x".to_vec(), b"x".to_vec()]);
    }

    #[tokio::test]
    async fn ts9271_app_resize_remembered_with_phone_active() {
        let dir = tempfile::tempdir().unwrap();
        let (daemon, _watchers) = Daemon::open(dir.path()).unwrap();
        let _ = daemon.phone();
        let spawned = daemon
            .terminals
            .spawn(contracts::terminal::SpawnParams {
                cwd: dir.path().to_string_lossy().into_owned(),
                command: Some(vec!["sh".into(), "-c".into(), "sleep 30".into()]),
                env: Default::default(),
                unset: Vec::new(),
                cols: 80,
                rows: 24,
                machine: None,
            })
            .await
            .unwrap();
        let (events, _) = mpsc::unbounded_channel();
        let mut conn = Conn {
            attested: false,
            settings_granted: false,
            guest: None,
            actor: Actor::user(),
            peer: None,
            peer_key: None,
            events,
            output: None,
        };
        let ok = daemon
            .dispatch_parsed(
                &mut conn,
                json!({
                    "jsonrpc": "2.0",
                    "id": 1,
                    "method": "terminal.resize",
                    "params": {"id": spawned.id, "cols": 153, "rows": 46}
                }),
                None,
            )
            .await
            .unwrap()
            .into_value()
            .unwrap();
        assert!(ok.get("result").is_some(), "{ok}");
        assert_eq!(
            daemon.terminals.last_size(),
            Some(terminal::Size {
                cols: 153,
                rows: 46
            })
        );
        let invalid = daemon
            .dispatch_parsed(
                &mut conn,
                json!({
                    "jsonrpc": "2.0",
                    "id": 2,
                    "method": "terminal.resize",
                    "params": {"id": spawned.id, "cols": 0, "rows": 46}
                }),
                None,
            )
            .await
            .unwrap()
            .into_value()
            .unwrap();
        assert_eq!(invalid["error"]["code"], code::INVALID_PARAMS);
        assert_eq!(
            daemon.terminals.last_size(),
            Some(terminal::Size {
                cols: 153,
                rows: 46
            })
        );
        daemon.terminals.kill(&spawned.id).await.unwrap();
    }
}
