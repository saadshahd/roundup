//! A40–A42: durable intake and user-authorized Steers, separate from Message delivery.
use crate::*;
use contracts::ask::{
    Ask, AskPart as Part, PickParams, PlaceParams, PlacedPart, Placement as Place, SendParams,
    State, Target,
};
use placement::{Destination, EarlierAsk, Guess, Placement, Request};
use std::collections::{HashMap, HashSet};

mod delivery;
mod extension;
mod guess;
mod parts;
mod placed;
mod store;
mod tokens;
pub use extension::{ExtensionModes, ExtensionSlot, with_attestation};
use parts::{earlier_part, stored_part, user_ctx};
use placed::placed_parts;
use store::Store;

pub struct Asks {
    shared: Arc<Intake>,
}
/// A9543a: how long a routed part may stay `queued` for a Door that never idles.
const QUEUED_BOUND: Duration = Duration::from_secs(300);
type StoreHook = Box<dyn FnOnce(Asks) + Send>;
struct Intake {
    before_store: Mutex<Option<StoreHook>>,
    #[cfg(test)]
    before_wait: Mutex<Option<Box<dyn FnOnce() + Send>>>,
    store: Mutex<Store>,
    agents: Arc<Agents>,
    placement: Arc<dyn Placement>,
    /// A8048: the next-Ask guess call, and the answer of the one in flight.
    guess: Arc<dyn Guess>,
    guessing: Mutex<Option<tokio::sync::watch::Receiver<Option<Option<String>>>>>,
    bus: Bus,
    /// Serialize call results in send order; delivery has one independent worker per Door.
    placing: Mutex<bool>,
    recovered: AtomicBool,
    doors: Mutex<HashSet<String>>,
    /// A9543a: when each routed part first read `queued` on this Daemon, for the 5-minute bound.
    queued_since: Mutex<HashMap<(String, usize), tokio::time::Instant>>,
    /// U6271a: the Project the owner fixed for an Ask whose Placement call is still pending.
    fixed: Mutex<HashMap<String, String>>,
    /// U8045c: the open Projects an Ask's tokens are read against, for an Ask whose Placement is still pending.
    scopes: Mutex<HashMap<String, tokens::Scope>>,
    /// EP19: the Asks whose `ask.send` came on an attested connection, until each is placed.
    attested: Mutex<HashSet<String>>,
    extensions: ExtensionSlot,
}

impl Agents {
    /// A39: use the same Adapter program as Door launches.
    pub fn placement_call(&self) -> impl Placement + use<> {
        self.launcher
            .placement()
            .in_project(&self.shared.project_dir)
    }
}

impl Asks {
    pub fn open(
        dir: &Path,
        bus: Bus,
        agents: Arc<Agents>,
        placement: Arc<dyn Placement>,
    ) -> Result<Self, OpenError> {
        let guess = agents.guess_call();
        Ok(Self {
            shared: Arc::new(Intake {
                before_store: Mutex::new(None),
                #[cfg(test)]
                before_wait: Mutex::new(None),
                store: Mutex::new(Store::open(dir)?),
                agents,
                placement,
                guess: Arc::new(guess),
                guessing: Mutex::new(None),
                bus,
                placing: Mutex::new(false),
                recovered: AtomicBool::new(false),
                doors: Mutex::new(HashSet::new()),
                queued_since: Mutex::new(HashMap::new()),
                fixed: Mutex::new(HashMap::new()),
                scopes: Mutex::new(HashMap::new()),
                attested: Mutex::new(HashSet::new()),
                extensions: ExtensionSlot::default(),
            }),
        })
    }

    /// U8047f test seam: runs once between a placed part's `placing` check and its store write.
    #[doc(hidden)]
    pub fn before_store(&self, hook: impl FnOnce(Asks) + Send + 'static) {
        if let Ok(mut slot) = self.shared.before_store.lock() {
            *slot = Some(Box::new(hook));
        }
    }

    /// EP19: where the Daemon binds the Extension host Asks to a Mode are delivered through.
    pub fn extension_slot(&self) -> ExtensionSlot {
        self.shared.extensions.clone()
    }
}

impl Intake {
    #[cfg(test)]
    fn before_wait(&self) {
        if let Some(transition) = self.before_wait.lock().unwrap().take() {
            transition();
        }
    }

    fn store(&self) -> Result<MutexGuard<'_, Store>, RpcError> {
        lock(&self.store, "Ask store")
    }
    fn emit(&self, id: &str) -> Result<Ask, RpcError> {
        let ask = self.store()?.get(id)?;
        self.bus.emit(
            Actor::user(),
            EventData::AskChanged {
                ask: Box::new(ask.clone()),
            },
        );
        Ok(ask)
    }

    fn enqueue(self: &Arc<Self>, ctx: Ctx) -> Result<(), RpcError> {
        let mut active = lock(&self.placing, "Ask placement worker")?;
        if *active {
            return Ok(());
        }
        *active = true;
        let shared = self.clone();
        tokio::spawn(async move {
            loop {
                let next = (|| {
                    let mut active = lock(&shared.placing, "Ask placement worker")?;
                    let next = shared.store()?.next_placing()?;
                    if next.is_none() {
                        *active = false;
                    }
                    Ok::<_, RpcError>(next)
                })();
                let ask = match next {
                    Ok(Some(ask)) => ask,
                    Ok(None) => return,
                    Err(err) => {
                        log::warn!("agents: Ask placement worker: {err}");
                        return;
                    }
                };
                if let Err(err) = shared.clone().place(user_ctx(&ctx), ask).await {
                    log::warn!("agents: Ask placement worker: {err}");
                    return;
                }
            }
        });
        Ok(())
    }

    fn recover(self: &Arc<Self>, ctx: &Ctx) -> Result<(), RpcError> {
        if self.recovered.swap(true, Ordering::SeqCst) {
            return Ok(());
        }
        let asks = self.store()?.list()?;
        for ask in asks {
            for (ord, part) in ask.parts.iter().enumerate() {
                if part.state != State::Queued {
                    continue;
                }
                match &part.placement {
                    Place::Routed { workstream, .. } => self.wake(ctx, workstream)?,
                    Place::New { .. } => self.start_new(ctx, &ask.id, ord),
                    _ => {}
                }
            }
        }
        Ok(())
    }

    async fn place(self: Arc<Self>, ctx: Ctx, ask: Ask) -> Result<(), RpcError> {
        let rail = self.agents.shared.tree()?;
        let captured = ask.parts.first().and_then(|part| match &part.placement {
            Place::Routed {
                workstream,
                project,
            } => Some((workstream.clone(), project.clone(), part)),
            _ => None,
        });
        let fixed = lock(&self.fixed, "fixed Projects")?.remove(&ask.id);
        let scope = lock(&self.scopes, "Ask scopes")?.remove(&ask.id);
        let attested = lock(&self.attested, "attested Asks")?.remove(&ask.id);
        let modes = self
            .extensions
            .0
            .get()
            .map(|host| host.modes())
            .unwrap_or_default();
        if captured.is_none()
            && let Some(part) = self
                .ask_to_extension(&ask, &rail, scope.as_ref(), attested)
                .await?
        {
            if self.stopped(&ask.id)? || !self.replace_unless_dropped(&ask.id, &[part])? {
                return Ok(());
            }
            self.emit(&ask.id)?;
            return Ok(());
        }
        let marked = if captured.is_some() {
            None
        } else {
            tokens::read(&ask.text, &rail, scope.as_ref(), fixed.as_deref(), &modes)
                .filter(|read| !ask.text.starts_with('@') || !read.modes.is_empty())
        };
        let fixed = marked
            .as_ref()
            .and_then(|marked| marked.fixed.clone())
            .or(fixed);
        let named = ask
            .text
            .strip_prefix('@')
            .filter(|_| captured.is_none() && marked.is_none())
            .and_then(|rest| {
                // Names may contain spaces. Match the longest supplied name before its separator.
                let max_prefix = rail
                    .iter()
                    .map(|node| node.name.chars().count() * 4)
                    .max()
                    .unwrap_or(0);
                rest.match_indices(' ')
                    .rev()
                    .filter(|(at, _)| *at <= max_prefix)
                    .find_map(|(at, _)| {
                        rail.iter()
                            .any(|node| {
                                node.kind() == NodeKind::Workstream
                                    && node.name.to_lowercase() == rest[..at].to_lowercase()
                            })
                            .then_some((&rest[..at], &rest[at + 1..]))
                    })
                    .or_else(|| rest.split_once(' '))
            });
        let parts = if let Some((workstream, project, first)) = captured {
            if !rail
                .iter()
                .any(|node| node.id == workstream && node.kind() == NodeKind::Workstream)
            {
                return self.fail(
                    &ask.id,
                    0,
                    first.clone(),
                    "the Workstream was removed".into(),
                );
            }
            vec![placement::AskPart {
                project,
                text: ask.text.clone(),
                destination: Destination::Routed { workstream },
            }]
        } else if let Some(tokens::Read {
            route: Some(route), ..
        }) = marked
        {
            vec![route.into_part(&ask.text)]
        } else if let Some((name, text)) = named {
            let ids: Vec<_> = rail
                .iter()
                .filter(|node| {
                    node.kind() == NodeKind::Workstream
                        && node.name.to_lowercase() == name.to_lowercase()
                })
                .map(|node| node.id.clone())
                .collect();
            let destination = match ids.as_slice() {
                [id] => Destination::Routed {
                    workstream: id.clone(),
                },
                [] => Destination::Unclear {
                    question: format!("No Workstream is named {name}"),
                    candidates: ids,
                },
                _ => Destination::Unclear {
                    question: format!("{} Workstreams are named {name}", ids.len()),
                    candidates: ids,
                },
            };
            vec![placement::AskPart {
                project: None,
                text: text.into(),
                destination,
            }]
        } else {
            // Only Asks stored before this one: newer sends, including sends whose placement is
            // still pending, are left out.
            let earlier = self
                .store()?
                .recent(Some(&ask.id), 5)
                .map_err(|_| RpcError::internal("the Ask is not stored"))?
                .into_iter()
                .map(|ask| EarlierAsk {
                    at: ask.at,
                    parts: ask.parts.into_iter().filter_map(earlier_part).collect(),
                })
                .collect();
            let request = tokens::request(
                ask.text.clone(),
                earlier,
                rail,
                scope.as_ref(),
                fixed.as_deref(),
                marked.as_ref(),
            );
            let log = |id: &str, cause: &str| log::warn!("agents: Ask {id}: {cause}");
            match &marked {
                Some(read) => {
                    let assigning = tokens::Assigning {
                        inner: self.placement.as_ref(),
                        read,
                    };
                    placement::place(&assigning, &ask.id, &request, log).await
                }
                None => placement::place(self.placement.as_ref(), &ask.id, &request, log).await,
            }
        };
        let mut parts: Vec<_> = parts
            .into_iter()
            .map(|part| stored_part(part, fixed.as_deref()))
            .collect();
        for part in &mut parts {
            if matches!(part.placement, Place::Extension { .. }) {
                *part = self.deliver_placed(part.clone(), &modes, attested).await;
            }
        }
        if self.stopped(&ask.id)? || !self.replace_unless_dropped(&ask.id, &parts)? {
            return Ok(());
        }
        self.emit(&ask.id)?;
        self.dispatch(&ctx, &ask.id, parts)?;
        Ok(())
    }

    fn replace_unless_dropped(
        self: &Arc<Self>,
        id: &str,
        parts: &[Part],
    ) -> Result<bool, RpcError> {
        let hook = lock(&self.before_store, "store hook")?.take();
        if let Some(hook) = hook {
            hook(Asks {
                shared: Arc::clone(self),
            });
        }
        Ok(self.store()?.replace(id, parts)?)
    }

    /// U8047b: the owner dropped the part while its Placement call was in flight; its answer is ignored.
    fn stopped(&self, id: &str) -> Result<bool, RpcError> {
        Ok(self
            .store()?
            .get(id)?
            .parts
            .iter()
            .any(|part| part.state == State::Dropped))
    }

    /// Start delivery of every queued part of a stored Ask.
    fn dispatch(self: &Arc<Self>, ctx: &Ctx, id: &str, parts: Vec<Part>) -> Result<(), RpcError> {
        for (ord, part) in parts.into_iter().enumerate() {
            match part.placement {
                Place::Routed { workstream, .. } => self.wake(ctx, &workstream)?,
                Place::New { .. } => self.start_new(ctx, id, ord),
                _ => {}
            }
        }
        Ok(())
    }

    fn start_new(self: &Arc<Self>, ctx: &Ctx, id: &str, ord: usize) {
        let shared = self.clone();
        let ctx = user_ctx(ctx);
        let id = id.to_owned();
        tokio::spawn(async move {
            if let Err(err) = shared.new_part(&ctx, &id, ord).await {
                log::warn!("agents: Ask {id} creation worker: {err}");
            }
        });
    }

    /// A42, A4452d: type the part's words byte for byte into the new Door once it takes input.
    async fn type_part(&self, workstream: &str, attempt: &str, text: &str) -> Result<(), RpcError> {
        // A7498a: bytes written with no receipt leave the part `typed`; only nothing written fails.
        let wrote = Arc::new(std::sync::atomic::AtomicBool::new(false));
        loop {
            let observed = self.agents.shared.events.observed.notified();
            let deadline = match self.agents.shared.runs().slot(workstream) {
                Some(Slot::Running(run))
                    if run.attempt() == attempt && !run.ended() && !run.closing() =>
                {
                    run.session_started()
                        .map(|started| started + START_DOOR_ACK_BOUND)
                }
                _ => return Err(RpcError::not_accepted("prompt not accepted")),
            };
            let Some(deadline) = deadline else {
                observed.await;
                continue;
            };
            match self
                .agents
                .shared
                .prompt(
                    workstream,
                    text,
                    None,
                    true,
                    Some(PromptRecord {
                        attempt: Some(attempt.to_owned()),
                        revision: None,
                        written: Some({
                            let wrote = Arc::clone(&wrote);
                            Arc::new(move |_| {
                                wrote.store(true, std::sync::atomic::Ordering::SeqCst);
                                Ok(())
                            })
                        }),
                        retry_enter: true,
                    }),
                )
                .await
                .map_err(PromptError::from)
            {
                Ok(()) => return Ok(()),
                Err(PromptError::Busy { .. }) if tokio::time::Instant::now() < deadline => {
                    tokio::time::timeout_at(deadline, observed)
                        .await
                        .map_err(|_| RpcError::not_accepted("prompt not accepted"))?;
                }
                Err(PromptError::NotAccepted { .. })
                    if wrote.load(std::sync::atomic::Ordering::SeqCst) =>
                {
                    return Ok(());
                }
                Err(_) => return Err(RpcError::not_accepted("prompt not accepted")),
            }
        }
    }

    async fn new_part(&self, ctx: &Ctx, id: &str, ord: usize) -> Result<(), RpcError> {
        let mut part = self
            .store()?
            .get(id)?
            .parts
            .get(ord)
            .ok_or_else(|| RpcError::internal("unknown Ask part"))?
            .clone();
        let Place::New { title, .. } = &part.placement else {
            return Ok(());
        };
        let title = title.clone();
        let project = match &part.placement {
            Place::New { project, .. } => project.clone(),
            _ => None,
        };
        // Claim before creating a Workstream; a crash may lose an effect, never duplicate it.
        part.state = State::Placing;
        if !self.store()?.update(id, ord, &part, State::Queued)? {
            return Ok(());
        }
        self.emit(id)?;
        let created = self.agents.call(ctx, "rail.createWorkstream", serde_json::json!({"name":title,"parent":null,"order":{"kind":"work","title":title,"ask":part.text,"limits":[]}})).await;
        let created = created.and_then(|node| {
            node.get("id")
                .and_then(Value::as_str)
                .map(str::to_owned)
                .ok_or_else(|| RpcError::internal("created Workstream has no id"))
        });
        let result = match created {
            Err(err) => Err(err),
            Ok(workstream) => {
                part.placement = Place::New {
                    title,
                    workstream: Some(workstream.clone()),
                    project,
                };
                self.store()?.update(id, ord, &part, State::Placing)?;
                self.emit(id)?;
                let result = self
                    .agents
                    .start_with_role(
                        ctx,
                        StartDoorParams {
                            prompt: None,
                            cols: None,
                            rows: None,
                            id: workstream.clone(),
                            model: None,
                            effort: None,
                            engine: None,
                            permission_mode: None,
                        },
                        None,
                        false,
                        Role::Door,
                        NodeKind::Workstream,
                    )
                    .await;
                match result {
                    Ok(node) => match node.attempt() {
                        None => Err(RpcError::internal("started Door has no attempt")),
                        Some(attempt) => match self
                            .agents
                            .first_steer_completion(&workstream, &attempt)
                            .await
                        {
                            Ok(FirstSteerCompletion::Submitted) => {
                                // A4452d: the Order went to the inbox; the user's words are typed.
                                self.type_part(&workstream, &attempt, &part.text).await
                            }
                            _ => Err(RpcError::not_accepted("prompt not accepted")),
                        },
                    },
                    Err(err) => {
                        self.agents
                            .shared
                            .rail()
                            .remove(crate::rail::agent_id(&workstream)?)?;
                        ctx.emit(EventData::RailChanged);
                        part.placement = match part.placement {
                            Place::New { title, project, .. } => Place::New {
                                title,
                                workstream: None,
                                project,
                            },
                            other => other,
                        };
                        Err(err)
                    }
                }
            }
        };
        match result {
            Ok(()) => part.state = State::Typed,
            Err(err) => {
                part.state = State::Failed;
                part.reason = Some(err.message);
            }
        }
        self.store()?.update(id, ord, &part, State::Placing)?;
        self.emit(id)?;
        Ok(())
    }
}

#[async_trait]
impl Module for Asks {
    fn namespaces(&self) -> &'static [&'static str] {
        &["ask"]
    }
    async fn call(&self, ctx: &Ctx, method: &str, value: Value) -> Result<Value, RpcError> {
        if ctx.actor.kind != ActorKind::User {
            return Err(RpcError::forbidden(
                "Ask methods carry a Steer from the user",
            ));
        }
        contracts::asks_methods!(rpc::dispatch_methods, Asks, self, ctx, method, value)
    }
}

impl Asks {
    async fn ask_send(
        &self,
        ctx: &Ctx,
        p: contracts::ask::SendParams,
    ) -> Result<contracts::ask::Ask, RpcError> {
        let shared = &self.shared;
        {
            let SendParams {
                text,
                submission,
                workstream,
                project,
                parts,
                projects,
            } = p;
            if submission
                .as_ref()
                .is_some_and(|id| id.is_empty() || id.len() > 128)
            {
                return Err(RpcError::new(
                    code::INVALID_PARAMS,
                    "invalid Ask submission identity",
                ));
            }
            if text.trim().is_empty() || text.len() > 32_768 {
                return Err(RpcError::new(
                    code::INVALID_PARAMS,
                    "Ask text must be non-empty and at most 32768 bytes",
                ));
            }
            let ask = {
                let mut store = shared.store()?;
                if let Some(id) = &submission
                    && let Some(ask) = store.replay(id, &text, workstream.as_deref())?
                {
                    return Ok(ask);
                }
                if let Some(id) = &workstream {
                    let node = shared.agents.shared.node(id)?;
                    if node.kind() != NodeKind::Workstream {
                        return Err(RpcError::new(
                            code::INVALID_PARAMS,
                            "target must be a Workstream",
                        ));
                    }
                }
                let placed = parts
                    .map(|parts| placed_parts(shared, &text, parts))
                    .transpose()?;
                let ask = store.insert(
                    text,
                    (shared.agents.shared.clock)(),
                    submission,
                    workstream,
                    placed,
                )?;
                let first_state = ask
                    .parts
                    .first()
                    .map(|part| part.state)
                    .ok_or_else(|| RpcError::internal("the Ask has no parts"))?;
                if let Some(project) = project.filter(|_| first_state == State::Placing) {
                    lock(&shared.fixed, "fixed Projects")?.insert(ask.id.clone(), project);
                }
                shared.note_attestation(&ask.id)?;
                if let Some(projects) = projects.filter(|_| first_state == State::Placing) {
                    let scope = projects
                        .into_iter()
                        .map(|each| (each.name, each.tree))
                        .collect();
                    lock(&shared.scopes, "Ask scopes")?.insert(ask.id.clone(), scope);
                }
                (ask, first_state)
            };
            let (ask, first_state) = ask;
            shared.recover(ctx)?;
            shared.emit(&ask.id)?;
            if first_state == State::Placing {
                shared.enqueue(user_ctx(ctx))?;
            } else {
                shared.dispatch(ctx, &ask.id, ask.parts.clone())?;
            }
            Ok(ask)
        }
    }

    /// U6271a: one Placement call across the supplied Projects; stores nothing, types nothing.
    async fn ask_place(
        &self,
        _ctx: &Ctx,
        p: contracts::ask::PlaceParams,
    ) -> Result<Vec<contracts::ask::PlacedPart>, RpcError> {
        let shared = &self.shared;
        let PlaceParams {
            text,
            projects,
            project,
        } = p;
        if text.trim().is_empty() || text.len() > 32_768 {
            return Err(RpcError::new(
                code::INVALID_PARAMS,
                "Ask text must be non-empty and at most 32768 bytes",
            ));
        }
        if projects.is_empty()
            || project
                .as_ref()
                .is_some_and(|fixed| !projects.iter().any(|each| &each.name == fixed))
        {
            return Err(RpcError::new(
                code::INVALID_PARAMS,
                "projects must list the open Projects, including the fixed one",
            ));
        }
        let earlier = shared
            .store()?
            .recent(None, 5)?
            .into_iter()
            .map(|ask| EarlierAsk {
                at: ask.at,
                parts: ask.parts.into_iter().filter_map(earlier_part).collect(),
            })
            .collect();
        // The owner of each Workstream, for a `routed` part the call left without a Project.
        let owners: Vec<(String, String)> = projects
            .iter()
            .flat_map(|each| {
                each.tree
                    .iter()
                    .map(|node| (node.id.clone(), each.name.clone()))
            })
            .collect();
        let only = match projects.as_slice() {
            [only] => Some(only.name.clone()),
            _ => None,
        };
        let fixed = project.or(only);
        let request = Request::across(
            text,
            earlier,
            projects
                .into_iter()
                .map(|each| (Some(each.name), each.tree))
                .collect(),
            fixed.as_deref(),
        );
        let id = format!("place-{}", (shared.agents.shared.clock)());
        let parts = placement::place(shared.placement.as_ref(), &id, &request, |id, cause| {
            log::warn!("agents: Ask {id}: {cause}")
        })
        .await;
        let placed: Vec<_> = parts
            .into_iter()
            .map(|mut part| {
                if let Destination::Routed { workstream } = &part.destination {
                    part.project = part.project.or_else(|| {
                        owners
                            .iter()
                            .find(|(id, _)| id == workstream)
                            .map(|(_, name)| name.clone())
                    });
                }
                let stored = stored_part(part, fixed.as_deref());
                PlacedPart {
                    text: stored.text,
                    placement: stored.placement,
                }
            })
            .collect();
        Ok(placed)
    }

    async fn ask_list(&self, _ctx: &Ctx) -> Result<Vec<contracts::ask::Ask>, RpcError> {
        let shared = &self.shared;
        Ok(shared.store()?.list()?)
    }

    async fn ask_pick(
        &self,
        ctx: &Ctx,
        p: contracts::ask::PickParams,
    ) -> Result<contracts::ask::Ask, RpcError> {
        let shared = &self.shared;
        {
            shared.recover(ctx)?;
            let PickParams {
                id,
                part: ord,
                target,
            } = p;
            let mut store = shared.store()?;
            let ask = store.get(&id)?;
            let mut part = ask
                .parts
                .get(ord)
                .ok_or_else(|| RpcError::new(code::INVALID_PARAMS, "unknown Ask part"))?
                .clone();
            let stoppable = matches!(part.state, State::Placing | State::Queued)
                && matches!(target, Target::Drop);
            if !stoppable && !matches!(part.state, State::Waiting | State::Failed) {
                return Err(RpcError::conflict("Ask part is not waiting or failed"));
            }
            let from = part.state;
            match target {
                Target::Drop => part.state = State::Dropped,
                Target::Workstream { id } => {
                    if shared
                        .agents
                        .shared
                        .node(&id)
                        .map_err(|_| RpcError::new(code::INVALID_PARAMS, "unknown Workstream"))?
                        .kind()
                        != NodeKind::Workstream
                    {
                        return Err(RpcError::new(
                            code::INVALID_PARAMS,
                            "target must be a Workstream",
                        ));
                    }
                    part.placement = Place::Routed {
                        workstream: id,
                        project: None,
                    };
                    part.state = State::Queued;
                }
                Target::New { title } => {
                    let title = title.unwrap_or_else(|| {
                        part.text
                            .split_whitespace()
                            .take(6)
                            .collect::<Vec<_>>()
                            .join(" ")
                    });
                    Order::Work {
                        title: Some(title.clone()),
                        ask: part.text.clone(),
                        done: None,
                        limits: vec![],
                    }
                    .validate_explicit()
                    .map_err(|err| RpcError::new(code::INVALID_PARAMS, err))?;
                    part.placement = Place::New {
                        title,
                        workstream: None,
                        project: None,
                    };
                    part.state = State::Queued;
                }
            }
            part.reason = None;
            lock(&shared.queued_since, "Ask queue clock")?.remove(&(id.clone(), ord));
            if !store.update(&id, ord, &part, from)? {
                return Err(RpcError::conflict("Ask part changed"));
            }
            drop(store);
            let ask = shared.emit(&id)?;
            match part.placement {
                Place::Routed { workstream, .. } if part.state == State::Queued => {
                    shared.wake(ctx, &workstream)?
                }
                Place::New { .. } if part.state == State::Queued => shared.start_new(ctx, &id, ord),
                _ => {}
            }
            Ok(ask)
        }
    }
}

fn lock<'a, T>(mutex: &'a Mutex<T>, what: &str) -> Result<MutexGuard<'a, T>, RpcError> {
    agent_lock(mutex).map_err(|_| RpcError::internal(format!("{what} lock is poisoned")))
}

#[cfg(test)]
#[path = "asks/readiness_tests.rs"]
mod readiness_tests;
