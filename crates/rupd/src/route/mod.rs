use super::*;
use crate::field::Field;

mod gates;
pub(crate) mod guest;
#[cfg(test)]
mod guest_tests;
pub(crate) mod marks;
pub(crate) mod policy;

use policy::{
    Actor as Caller, After, Entry, Gate, Policy, policy, reads_a_pad, refused_while_stopping,
};

/// EP1: a method behind `Gate::Attested` runs only on a connection that sent the start's secret.
pub(crate) fn require_attested(gate: Gate, conn: &Conn) -> Result<(), RpcError> {
    if gate == Gate::Attested && !conn.attested {
        return Err(RpcError::forbidden("not attested"));
    }
    Ok(())
}

/// The `owner` of a `todo.create` or `todo.assign`.
#[derive(serde::Deserialize)]
pub(crate) struct OwnerOnly {
    pub(crate) owner: Option<Actor>,
}

/// The `home` of a `todo.move` or `pad.move`.
#[derive(serde::Deserialize)]
pub(crate) struct HomeOnly {
    pub(crate) home: Option<String>,
}

/// What `report_once` did with a call.
enum Report {
    /// A repeat: acked, not applied.
    Ack(Value),
    Applied(Result<Value, RpcError>),
}

impl Daemon {
    /// Answer one request line. Notifications (no `id`) get no answer.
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

    /// `dispatch` for a line the caller already parsed.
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
        // SH13: a person who has not joined yet may only knock and prove.
        if conn.peer_key.is_some() && !policy::open_to_unjoined(method) {
            let outcome = Err(RpcError::method_not_found(method));
            return Some(Self::envelope(id?, outcome));
        }
        let row = policy(method);
        let params_name = params
            .get("name")
            .and_then(Value::as_str)
            .map(str::to_owned);
        let input = (!method.starts_with("feedback.")
            && (conn.actor.kind == ActorKind::Agent
                || actor
                    .as_ref()
                    .is_some_and(|who| who.kind == ActorKind::Agent)))
        .then(|| agents::call_input(&params));
        // Only a method the table knows is counted, so a stream of made-up names grows nothing.
        let counted = row.is_some();
        let work = Box::pin(self.answer(conn, row, actor, method, params));
        let outcome = if counted {
            rpc::busy::method_scope(method, work).await
        } else {
            work.await
        };
        if let (Err(err), Some(input)) = (&outcome, input)
            && conn.actor.kind == ActorKind::Agent
            && !self.reads_a_deleted_pad(method, err, &params_name)
            && !refused_while_stopping(method, err)
        {
            let recorded = self
                .agents
                .record_failed_call(&conn.actor.id, method, err, &input);
            if matches!(recorded, Ok(false)) {
                let agents = Arc::clone(&self.agents);
                let (agent, tool, failure) =
                    (conn.actor.id.clone(), method.to_owned(), err.clone());
                tokio::task::spawn_blocking(move || {
                    agents.record_failed_call_when_free(&agent, &tool, &failure, &input)
                });
            }
        }
        Some(Self::envelope(id?, outcome))
    }

    fn reads_a_deleted_pad(&self, method: &str, err: &RpcError, name: &Option<String>) -> bool {
        reads_a_pad(method)
            && err.code == code::NOT_FOUND
            && name
                .as_deref()
                .is_some_and(|name| self.pads.is_deleted_name(name).unwrap_or(false))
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
                    // A child may not turn its Terminal keystrokes into a user's answer by claiming
                    // `user`; H21's caller identity applies here. The wire reader already resolved it.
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
                        // Every guard in `route_inner` passes a ping.
                        Ok(rpc::Reply::Json(builtin::ping_json(self)))
                    }
                    Entry::Routed => {
                        if row.after == After::AgentSignal {
                            self.watch_context(&params);
                            self.watch_quota(&params);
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

    /// MC20: a call whose params carry `report` (`<agent>:<seq>`) applies only above the Agent's
    /// Mark, which advances once the apply succeeded; a repeat is acked and ignored. A call with
    /// no `report` is applied as before.
    async fn report_once(
        &self,
        conn: &mut Conn,
        method: &str,
        params: Value,
    ) -> Result<Report, RpcError> {
        // Only `agent.signal` takes a `report` id; the Message methods' `report` is another thing.
        let Some(report) = Some(method)
            .filter(|m| *m == "agent.signal")
            .and_then(|_| params.get("report"))
            .and_then(Value::as_str)
            .map(str::to_owned)
        else {
            return Ok(Report::Applied(self.route(conn, method, params).await));
        };
        let (agent, seq) = report
            .rsplit_once(':')
            .and_then(|(agent, seq)| Some((agent, seq.parse::<u64>().ok().filter(|n| *n > 0)?)))
            .ok_or_else(|| {
                RpcError::new(
                    rpc::code::INVALID_PARAMS,
                    "report must be <agent>:<seq>, seq from 1",
                )
            })?;
        let live = self.reports.of(agent);
        let mut mark = live.lock().await;
        let path = self.data_dir.join("project.db");
        let read = match mark.seq {
            Some(read) => read,
            None => {
                let who = agent.to_owned();
                let read = mark
                    .with_db(path.clone(), move |db| crate::data::read_mark(db, &who))
                    .await
                    .map_err(RpcError::internal)?;
                mark.seq = Some(read);
                read
            }
        };
        if seq <= read {
            return Ok(Report::Ack(serde_json::json!({ "ack": report })));
        }
        let routed = self.route(conn, method, params).await;
        if routed.is_ok() {
            let who = agent.to_owned();
            mark.with_db(path, move |db| crate::data::write_mark(db, &who, seq))
                .await
                .map_err(RpcError::internal)?;
            mark.seq = Some(seq);
        }
        Ok(Report::Applied(routed))
    }

    /// `rail.tree`, read as typed nodes and written once as JSON text. No guard in `route_inner`
    /// applies to it (it names no child and no Terminal), so this keeps only its entry steps.
    async fn rail_reply(&self) -> Result<rpc::Reply, RpcError> {
        rpc::json(&self.presented_rail().await?)
    }

    /// DCL2, DCL10, DCL10c: `rail.tree` as a connection reads it: each Workstream's state, and
    /// each stopped Door's waiting count, read from the stored backlog on every reply; a
    /// Workstream whose Door has a live program carries none.
    pub(crate) async fn presented_rail(&self) -> Result<Vec<contracts::agent::RailNode>, RpcError> {
        let counts = match self.sender.get() {
            Some(messages) => messages.waiting_counts().await?,
            None => Default::default(),
        };
        // DCL5: a stalled Door shows its own stall on its row; it is sent no Message about it.
        let stalled = self.agents.stalled(crate::facts::STALL_MS);
        let mut nodes = self.rail.tree()?;
        let undelivered = self.agents.undelivered_prompts();
        for node in &mut nodes {
            let wait = self.agents.resume_wait(&node.base.id);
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
            }
        }
        for node in &nodes {
            if node.parent.is_none()
                && let Some(link) = self.agents.ci_link_of(&node.id)?
                && let Some(dir) = link.dir
            {
                self.extensions.placed_if_new(&node.id, &dir);
            }
        }
        Ok(self.extensions.on_rail(nodes))
    }

    async fn queue_refused_prompt(
        &self,
        conn: &Conn,
        params: &Value,
        refused: &RpcError,
    ) -> Result<Value, RpcError> {
        if refused.code == code::NOT_FOUND && refused.message.ends_with("is not running") {
            return Err(RpcError::new(
                refused.code,
                format!("{}; leave it a Message with message_send", refused.message),
            ));
        }
        if refused.code != code::BUSY {
            return Err(refused.clone());
        }
        self.queue_prompt(conn, params).await
    }

    fn waiting(message: u32) -> Result<Value, RpcError> {
        rpc::reply(&contracts::agent::PromptReply {
            waiting: Some(true),
            message: Some(message),
            text: Some(format!(
                "Agent is working and the text is queued as Message {message}; it is written when the Agent is idle."
            )),
        })
    }

    async fn pending_prompt(&self, conn: &Conn, params: &Value) -> Result<Option<u32>, RpcError> {
        let pending = self
            .reader()
            .call::<Vec<contracts::message::Message>>(
                "message",
                "message.list",
                serde_json::json!({"to": params.get("id"), "status": "pending"}),
                conn.actor.clone(),
            )
            .await?;
        let text = params.get("text").and_then(Value::as_str);
        let to = params.get("id").and_then(Value::as_str);
        Ok(pending
            .iter()
            .find(|m| {
                m.from.id == conn.actor.id
                    && Some(m.to.as_str()) == to
                    && Some(m.body.as_str()) == text
            })
            .map(|m| m.id))
    }

    async fn queue_prompt(&self, conn: &Conn, params: &Value) -> Result<Value, RpcError> {
        if let Some(first) = self.pending_prompt(conn, params).await? {
            return Self::waiting(first);
        }
        let queued = self
            .reader()
            .call::<contracts::message::Message>(
                "message",
                "message.send",
                serde_json::json!({
                    "to": params.get("id"),
                    "kind": "note",
                    "body": params.get("text"),
                }),
                conn.actor.clone(),
            )
            .await?;
        Self::waiting(queued.id)
    }

    pub(crate) async fn route_inner(
        &self,
        conn: &mut Conn,
        method: &str,
        params: Value,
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
            Gate::Owner => self.require_owner(&params).await?,
            Gate::UserOrAsker => self.require_user_or_asker(&conn.actor, &params)?,
            Gate::Terminal | Gate::ChildRead => {
                if row.gate == Gate::ChildRead
                    && let Some(id) = params.get("id").and_then(|v| v.as_str())
                    && self.terminals.owner(id).is_none()
                {
                    return Err(self.agents.not_a_terminal(&conn.actor, id));
                }
                if policy::closes_terminal(method)
                    && let Some(id) = params.get("id").and_then(|v| v.as_str())
                {
                    self.agents.guard_terminal_close(id)?;
                }
                self.guard_terminal_read(&conn.actor, row.gate == Gate::ChildRead, &params)
                    .await?;
            }
            Gate::Show => {
                self.guard_terminal(&conn.actor, false, &params, true)
                    .await?;
            }
            Gate::Open => self.guard_terminal_open(&conn.actor, &params)?,
            Gate::RouteSet => self.guard_route_set(&conn.actor, &params)?,
            Gate::TerminalResize => {
                self.guard_terminal_read(&conn.actor, false, &params)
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
                return self
                    .remove_selection(&conn.actor, rpc::params(params)?)
                    .await;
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
                    return self
                        .remove_workstream(&conn.actor, &id, removal.scope.unwrap_or_default())
                        .await;
                }
            }
            Gate::SetVisibility => {
                let p: contracts::agent::SetVisibilityParams = rpc::params(params.clone())?;
                // Run target and actor guards before looking at Message evidence.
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
            self.ci_note_run(&params)?
        } else {
            None
        };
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
        let reread = match row.after {
            After::MessageSend => note_run.is_some(),
            After::PromptQueue | After::Spawn | After::PadPick => true,
            _ => false,
        };
        let (sent, params) = if reread {
            (params.clone(), params)
        } else {
            (params, Value::Null)
        };
        let outcome =
            agents::with_attestation(conn.attested, module.call(&ctx, method, sent)).await;
        if let (Some(run_key), Ok(_)) = (&note_run, &outcome) {
            let body = params
                .get("body")
                .and_then(Value::as_str)
                .unwrap_or_default();
            crate::ci_notes::push(&self.project, run_key, body).await?;
        }
        match row.after {
            After::PromptQueue if let Err(refused) = &outcome => {
                return self.queue_refused_prompt(conn, &params, refused).await;
            }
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
        // Warm only entry tasks, not either measured request or envelope.
        rt.block_on(daemon.dispatch(&mut conn, r#"{"id":0,"method":"daemon.ping"}"#, None));
        rt.block_on(async {
            tokio::task::yield_now().await;
            tokio::task::yield_now().await;
        });
        let (mut old_reply, mut new_reply) = (None, None);
        let before = allocation_counter::measure(|| {
            // Check 3's two clones; production below supplies identical guards, decode and effect.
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
