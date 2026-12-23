use std::borrow::Cow;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use bytes::Bytes;

use async_trait::async_trait;
use contracts::{Actor, Event, EventData, SubscribeParams, Verb};
use provenance::Touches;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use tokio::sync::broadcast;

use crate::error::RpcError;

/// How many Events the log keeps (D11): the one number that bounds it.
pub const EVENT_WINDOW: u64 = 10_000;

/// Where the Daemon saves Events (D10). The Daemon's `project.db` implements it.
pub trait EventLog: Send + Sync {
    /// Save `event` and return its Event number.
    fn append(&self, event: &Event) -> Result<u64, RpcError>;
    /// Up to `limit` saved Events numbered above `after`, oldest first, each with its saved text.
    fn read(&self, after: u64, limit: usize) -> Result<Vec<(u64, Bytes)>, RpcError>;
    /// The oldest number the log still keeps and the highest it has saved; the oldest is the
    /// highest plus one when the log is empty.
    fn bounds(&self) -> Result<(u64, u64), RpcError>;
    /// `append` for an Event the Bus already numbered and encoded once: `event.seq` is its number
    /// and `json` its text. Keeps it for replay without touching storage; `flush` writes it.
    fn append_encoded(&self, event: &Event, _json: &Bytes) -> Result<u64, RpcError> {
        self.append(event)
    }
    /// Write what `append_encoded` kept to storage. The Bus holds no lock while it runs and never
    /// runs two at once.
    fn flush(&self) -> Result<(), RpcError> {
        Ok(())
    }
}

const FRAME_HEAD: &[u8] = br#"{"jsonrpc":"2.0","method":"event","params":"#;

const SEQ_HEAD: &[u8] = br#"{"seq":"#;

/// An Event encoded once, as the `event` notification line every subscriber writes. Clones share
/// the one buffer.
#[derive(Clone)]
pub struct Published(Arc<Encoded>);

struct Encoded {
    seq: Option<u64>,
    event: Option<Event>,
    line: Bytes,
    json: std::ops::Range<usize>,
}

impl Published {
    pub fn new(event: Event) -> Result<Self, RpcError> {
        let mut line = Vec::with_capacity(512);
        line.extend_from_slice(FRAME_HEAD);
        serde_json::to_writer(&mut line, &event).map_err(RpcError::internal)?;
        Ok(Self::framed(event.seq, Some(event), line))
    }

    pub fn saved(seq: u64, json: &[u8]) -> Self {
        let mut line = Vec::with_capacity(FRAME_HEAD.len() + json.len() + 2);
        line.extend_from_slice(FRAME_HEAD);
        match json.strip_prefix(b"{") {
            Some(rest) if !json.starts_with(SEQ_HEAD) => {
                line.extend_from_slice(SEQ_HEAD);
                line.extend_from_slice(seq.to_string().as_bytes());
                line.push(b',');
                line.extend_from_slice(rest);
            }
            _ => line.extend_from_slice(json),
        }
        Self::framed(Some(seq), None, line)
    }

    fn framed(seq: Option<u64>, event: Option<Event>, mut line: Vec<u8>) -> Self {
        let end = line.len();
        line.extend_from_slice(b"}\n");
        Self(Arc::new(Encoded {
            seq,
            event,
            line: Bytes::from(line),
            json: FRAME_HEAD.len()..end,
        }))
    }

    pub fn seq(&self) -> Option<u64> {
        self.0.seq
    }

    pub fn event(&self) -> Result<Cow<'_, Event>, RpcError> {
        match &self.0.event {
            Some(event) => Ok(Cow::Borrowed(event)),
            None => decode(self.0.seq, &self.json()).map(Cow::Owned),
        }
    }

    pub fn into_event(self) -> Result<Event, RpcError> {
        match Arc::try_unwrap(self.0) {
            Ok(Encoded {
                event: Some(event), ..
            }) => Ok(event),
            Ok(encoded) => decode(encoded.seq, &encoded.line.slice(encoded.json)),
            Err(shared) => Self(shared).event().map(Cow::into_owned),
        }
    }

    /// The whole notification, newline included.
    pub fn line(&self) -> Bytes {
        self.0.line.clone()
    }

    fn json(&self) -> Bytes {
        self.0.line.slice(self.0.json.clone())
    }
}

fn decode(seq: Option<u64>, json: &[u8]) -> Result<Event, RpcError> {
    let mut event: Event = serde_json::from_slice(json).map_err(RpcError::internal)?;
    event.seq = seq.or(event.seq);
    Ok(event)
}

/// A live receiver of Events, in Event-number order.
pub struct Live(broadcast::Receiver<Published>);

impl Live {
    pub async fn recv(&mut self) -> Result<Event, broadcast::error::RecvError> {
        loop {
            if let Ok(event) = self.0.recv().await?.into_event() {
                return Ok(event);
            }
        }
    }

    pub fn blocking_recv(&mut self) -> Result<Event, broadcast::error::RecvError> {
        loop {
            if let Ok(event) = self.0.blocking_recv()?.into_event() {
                return Ok(event);
            }
        }
    }

    pub fn try_recv(&mut self) -> Result<Event, broadcast::error::TryRecvError> {
        loop {
            if let Ok(event) = self.0.try_recv()?.into_event() {
                return Ok(event);
            }
        }
    }
}

struct Shared {
    sender: broadcast::Sender<Published>,
    log: Option<Arc<dyn EventLog>>,
    /// Parked across numbering, keeping and publishing, never across a write to storage, so the
    /// log order is the live order and a subscriber that takes it sees the log's highest number
    /// and the live ring meet with no gap. Holds the highest number given, once known.
    order: Mutex<Option<u64>>,
    flushing: AtomicBool,
    dirty: AtomicBool,
}

/// The typed event bus. Cheap to clone; every clone sends to the same subscribers.
#[derive(Clone)]
pub struct Bus {
    shared: Arc<Shared>,
    capacity: usize,
}

impl Default for Bus {
    fn default() -> Self {
        Self::new()
    }
}

impl Bus {
    /// A Bus that saves nothing: its Events carry no number.
    pub fn new() -> Self {
        Self::build(None)
    }

    /// A Bus that saves every Event in `log` (D10).
    pub fn with_log(log: Arc<dyn EventLog>) -> Self {
        Self::build(Some(log))
    }

    fn build(log: Option<Arc<dyn EventLog>>) -> Self {
        // Tokio rounds its ring to a power of two; report the retained event count.
        let capacity = 1024_usize.next_power_of_two();
        Self {
            shared: Arc::new(Shared {
                sender: broadcast::channel(capacity).0,
                log,
                order: Mutex::new(None),
                flushing: AtomicBool::new(false),
                dirty: AtomicBool::new(false),
            }),
            capacity,
        }
    }

    pub fn subscribe(&self) -> Live {
        Live(self.shared.sender.subscribe())
    }

    /// How many receivers are subscribed now.
    pub fn receiver_count(&self) -> usize {
        self.shared.sender.receiver_count()
    }

    /// Maximum retained events before an unread receiver reports lag.
    pub fn capacity(&self) -> usize {
        self.capacity
    }

    /// Publish an event, saving it first. Having no subscribers is
    /// normal, not an error.
    pub fn emit(&self, actor: Actor, data: EventData) {
        let mut event = Event {
            seq: None,
            actor,
            data,
        };
        if matches!(event.data, EventData::AgentResourcesChanged(_)) {
            let _order = self.shared.order.lock().unwrap_or_else(|e| e.into_inner());
            match Published::new(event) {
                Ok(published) => {
                    let _ = self.shared.sender.send(published);
                }
                Err(err) => log::warn!("rpc: an event was not sent: {}", err.message),
            }
            return;
        }
        {
            let mut highest = self.shared.order.lock().unwrap_or_else(|e| e.into_inner());
            let published = match &self.shared.log {
                None => Published::new(event),
                Some(log) => {
                    let next = match *highest {
                        Some(highest) => Ok(highest + 1),
                        None => log.bounds().map(|(_, highest)| highest + 1),
                    };
                    next.and_then(|seq| {
                        event.seq = Some(seq);
                        let published = Published::new(event)?;
                        log.append_encoded(&*published.event()?, &published.json())?;
                        *highest = Some(seq);
                        Ok(published)
                    })
                }
            };
            match published {
                Ok(published) => {
                    let _ = self.shared.sender.send(published);
                }
                Err(err) => {
                    log::warn!("rpc: an event was not saved: {}", err.message);
                    return;
                }
            }
        }
        self.flush();
    }

    /// Write kept Events to the log from the emitting thread, unless another thread already is:
    /// that one loops until nothing is left, so a stalled write holds back no emit.
    fn flush(&self) {
        let Some(log) = &self.shared.log else { return };
        self.shared.dirty.store(true, Ordering::SeqCst);
        while self
            .shared
            .flushing
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_ok()
        {
            while self.shared.dirty.swap(false, Ordering::SeqCst) {
                if let Err(err) = log.flush() {
                    log::warn!("rpc: events were not written: {}", err.message);
                }
            }
            self.shared.flushing.store(false, Ordering::SeqCst);
            if !self.shared.dirty.load(Ordering::SeqCst) {
                break;
            }
        }
    }

    /// Every saved Event numbered above `after`, oldest first, and the highest saved number (B44):
    /// for a reader that decides from the log once and then follows the live Events. `EVENTS_EXPIRED`
    /// when the log no longer keeps `after + 1`; no log is an empty answer.
    pub fn saved_after(&self, after: u64) -> Result<(Vec<Event>, u64), RpcError> {
        let _order = self.shared.order.lock().unwrap_or_else(|e| e.into_inner());
        let Some(log) = &self.shared.log else {
            return Ok((Vec::new(), 0));
        };
        let (oldest, highest) = log.bounds()?;
        if after + 1 < oldest {
            return Err(RpcError {
                code: crate::error::code::EVENTS_EXPIRED,
                data: Some(contracts::RpcErrorData::EventsExpired { oldest }),
                message: format!(
                    "after {after} is older than the log keeps; the oldest kept Event number is {oldest}"
                ),
            });
        }
        let mut events = Vec::new();
        let mut last = after;
        while last < highest {
            let chunk = log.read(last, CHUNK)?;
            let Some((newest, _)) = chunk.last() else {
                break;
            };
            last = *newest;
            for (seq, json) in &chunk {
                events.push(decode(Some(*seq), json)?);
            }
        }
        Ok((events, highest))
    }

    /// Subscribe from an Event number: every saved Event above `after` from the log, then every
    /// later one live, each once (D11). With `kept`, queue every retained Event under the append
    /// lock so pruning cannot remove accepted replay. With neither, only new Events.
    pub fn subscribe_after(&self, params: SubscribeParams) -> Result<Subscription, RpcError> {
        let SubscribeParams { after, kept, names } = params;
        if let Some(unknown) = names
            .iter()
            .flatten()
            .find(|name| !contracts::describe::EVENT_NAMES.contains(&name.as_str()))
        {
            return Err(RpcError::new(
                crate::error::code::INVALID_PARAMS,
                format!("unknown Event name {unknown}"),
            ));
        }
        let names = (kept || after.is_some()).then_some(names).flatten();
        if kept && after.is_some() {
            return Err(RpcError::new(
                crate::error::code::INVALID_PARAMS,
                "kept cannot be combined with after",
            ));
        }
        let _order = self.shared.order.lock().unwrap_or_else(|e| e.into_inner());
        let live = self.shared.sender.subscribe();
        let (mut last, mut replay_end) = (0, 0);
        if let Some(log) = &self.shared.log {
            let (oldest, highest) = log.bounds()?;
            replay_end = highest;
            last = match after {
                Some(after) if after > highest => {
                    return Err(RpcError::new(
                        crate::error::code::INVALID_PARAMS,
                        format!("after {after} is above the highest saved Event number {highest}"),
                    ));
                }
                Some(after) if after + 1 < oldest => {
                    return Err(RpcError {
                        code: crate::error::code::EVENTS_EXPIRED,
                        data: Some(contracts::RpcErrorData::EventsExpired { oldest }),
                        message: format!(
                            "after {after} is older than the log keeps; the oldest kept Event number is {oldest}: start without `--after`, or pass `--after {}`",
                            oldest - 1
                        ),
                    });
                }
                Some(after) => after,
                None if kept => oldest - 1,
                None => highest,
            };
        }
        let mut subscription = Subscription {
            log: self.shared.log.clone(),
            live,
            last,
            replay_end,
            backlog: VecDeque::new(),
            names,
        };
        if kept {
            subscription.read_log(replay_end)?;
        }
        Ok(subscription)
    }
}

/// How many Events one read of the log returns.
const CHUNK: usize = 256;

/// One subscriber's stream: the log first, the live ring after, and the log again whenever the
/// ring dropped Events this subscriber had not read.
pub struct Subscription {
    log: Option<Arc<dyn EventLog>>,
    live: broadcast::Receiver<Published>,
    /// The highest Event number queued or returned.
    last: u64,
    /// The highest number saved when this subscription began: the log serves up to it, the live
    /// ring serves above it.
    replay_end: u64,
    backlog: VecDeque<Published>,
    names: Option<Vec<String>>,
}

impl Subscription {
    /// The highest Event number saved when this subscription began; 0 for an empty or absent log.
    pub fn head(&self) -> u64 {
        self.replay_end
    }

    /// The next Event, skipping saved text that no longer decodes; `None` once the log and Bus end.
    pub async fn next(&mut self) -> Option<Event> {
        loop {
            match self.next_published().await?.into_event() {
                Ok(event) => return Some(event),
                Err(err) => log::warn!("rpc: a saved Event was skipped: {}", err.message),
            }
        }
    }

    /// `next`, as the one encoded buffer every subscriber of the Event shares.
    pub async fn next_published(&mut self) -> Option<Published> {
        loop {
            if let Some(event) = self.backlog.pop_front() {
                return Some(event);
            }
            if self.last < self.replay_end {
                self.fill(self.replay_end);
                continue;
            }
            match self.live.recv().await {
                Ok(event) => match event.seq() {
                    Some(seq) if seq <= self.last => {}
                    Some(seq) => {
                        self.fill(seq - 1);
                        self.last = seq;
                        self.backlog.push_back(event);
                    }
                    None => return Some(event),
                },
                // The ring dropped Events; the log has them. The ring's later Events at or below
                // what the log gave are skipped above.
                Err(broadcast::error::RecvError::Lagged(_)) => {
                    let end = self.log.as_ref().and_then(|l| l.bounds().ok()).map(|b| b.1);
                    self.fill(end.unwrap_or(self.last));
                }
                Err(broadcast::error::RecvError::Closed) => return None,
            }
        }
    }

    /// Queue the saved Events above `last` up to `until`.
    fn fill(&mut self, until: u64) {
        if let Err(err) = self.read_log(until) {
            log::warn!("rpc: the event log was not read: {}", err.message);
        }
        // Numbers the log no longer keeps are not coming; do not wait on them.
        self.last = self.last.max(until);
    }

    fn read_log(&mut self, until: u64) -> Result<(), RpcError> {
        let Some(log) = &self.log else { return Ok(()) };
        while self.last < until {
            let saved = log.read(self.last, CHUNK)?;
            if saved.is_empty() {
                break;
            }
            for (seq, json) in saved {
                if seq > until {
                    return Ok(());
                }
                self.last = seq;
                if seq <= self.replay_end
                    && self
                        .names
                        .as_ref()
                        .is_some_and(|names| !listed(names, &json))
                {
                    continue;
                }
                self.backlog.push_back(Published::saved(seq, &json));
            }
        }
        Ok(())
    }
}

fn listed(names: &[String], json: &[u8]) -> bool {
    #[derive(serde::Deserialize)]
    struct Named {
        name: String,
    }
    serde_json::from_slice::<Named>(json).is_ok_and(|named| names.contains(&named.name))
}

/// What one call knows: who made it, where to publish events, where to log Touches.
pub struct Ctx {
    pub actor: Actor,
    pub bus: Bus,
    pub touches: Arc<Touches>,
}

impl Ctx {
    /// Log a read or write of `item` (`todo:<id>`, `pad:<name>` or `agent:<id>`) by the caller.
    pub fn touch(&self, verb: Verb, item: &str) -> Result<(), RpcError> {
        self.touches
            .record(&self.actor, verb, item)
            .map_err(RpcError::internal)
    }

    /// Publish an event caused by this call.
    pub fn emit(&self, data: EventData) {
        self.bus.emit(self.actor.clone(), data);
    }
}

/// One module of the Daemon. Owns one or more method namespaces (the part before the first dot).
/// A module's answer to a call: a `Value`, or JSON text already written, which the Daemon sends
/// without first building a `Value` tree for it.
pub enum Reply {
    Value(Value),
    Json(String),
}

#[async_trait]
pub trait Module: Send + Sync {
    fn namespaces(&self) -> &'static [&'static str];

    /// `method` is the full name, for example `todo.create`.
    async fn call(&self, ctx: &Ctx, method: &str, params: Value) -> Result<Value, RpcError>;

    /// `call`, for a method whose reply is large enough that its `Value` tree costs more than
    /// writing it. The default wraps `call`.
    async fn call_reply(&self, ctx: &Ctx, method: &str, params: Value) -> Result<Reply, RpcError> {
        self.call(ctx, method, params).await.map(Reply::Value)
    }

    /// OC8734a: a number that differs from the last answer after any write to the module's store,
    /// whoever made it, and after no read; a module that cannot say answers `None`, and a caller
    /// then reads.
    fn revision(&self) -> Option<u64> {
        None
    }
}

/// Decode request parameters; a bad shape is the caller's error.
pub fn params<T: DeserializeOwned>(value: Value) -> Result<T, RpcError> {
    serde_path_to_error::deserialize(value).map_err(|err| {
        let path = err.path().to_string();
        let why = err.inner().to_string();
        let message = if path != "." && why.starts_with("must ") {
            format!("invalid params: {path} {why}")
        } else {
            format!("invalid params: {why}")
        };
        RpcError::new(crate::error::code::INVALID_PARAMS, message)
    })
}

/// Encode a result as JSON text, for `Module::call_reply`.
pub fn json<T: Serialize>(value: &T) -> Result<Reply, RpcError> {
    serde_json::to_string(value)
        .map(Reply::Json)
        .map_err(RpcError::internal)
}

/// Encode a result.
pub fn reply<T: Serialize>(value: &T) -> Result<Value, RpcError> {
    serde_json::to_value(value).map_err(RpcError::internal)
}

/// Marks a handler that takes the decoded params.
pub struct WithParams;
/// Marks a handler of a method with no params: it takes the context only.
pub struct CtxOnly;

/// A type a handler may return for the declared result `R`: `R` itself, or a type its owner
/// implements this for when the wire bytes must stay as the answerer sent them.
pub trait Declared<R> {}

impl<R> Declared<R> for R {}

/// A typed handler, called by `dispatch_methods!`: `P` and `R` are the declared params and result,
/// `C` the context the owner passes (`&Ctx`, or the Daemon's connection).
#[allow(async_fn_in_trait)]
pub trait Handler<S, C, P, R, M> {
    /// Decode `value` into `P`, call the handler, encode the `R` it returns.
    async fn run(self, this: &S, ctx: C, value: Value) -> Result<Value, RpcError>;
}

impl<F, S, C, P, R, Q, E> Handler<S, C, P, R, WithParams> for F
where
    F: AsyncFn(&S, C, P) -> Result<Q, E>,
    P: DeserializeOwned,
    Q: Serialize + Declared<R>,
    E: Into<RpcError>,
{
    async fn run(self, this: &S, ctx: C, value: Value) -> Result<Value, RpcError> {
        let params = params::<P>(value)?;
        reply(&self(this, ctx, params).await.map_err(Into::into)?)
    }
}

impl<F, S, C, R, Q, E> Handler<S, C, (), R, CtxOnly> for F
where
    F: AsyncFn(&S, C) -> Result<Q, E>,
    Q: Serialize + Declared<R>,
    E: Into<RpcError>,
{
    async fn run(self, this: &S, ctx: C, _value: Value) -> Result<Value, RpcError> {
        reply(&self(this, ctx).await.map_err(Into::into)?)
    }
}

/// Expand an owning module's declarations into its async dispatcher: each arm decodes the request
/// into the declared params, calls the typed handler `Self::<handler>(&self, ctx, params)` and
/// encodes the declared result. A handler returning anything else does not compile:
///
/// ```compile_fail
/// use rpc::{Ctx, RpcError};
/// struct Owner;
/// impl Owner {
///     async fn create(&self, _ctx: &Ctx, _p: u8) -> Result<serde_json::Value, RpcError> {
///         Ok(serde_json::Value::Null)
///     }
///     async fn dispatch(&self, ctx: &Ctx, method: &str, value: serde_json::Value) -> Result<serde_json::Value, RpcError> {
///         rpc::dispatch_methods!([Self, self, ctx, method, value] "todo.create": u8 => String, create, all();)
///     }
/// }
/// ```
#[macro_export]
macro_rules! dispatch_methods {
    ([$owner:ty, $this:ident, $ctx:ident, $method:ident, $value:ident]
     $($wire:literal: $params:ty => $result:ty, $handler:ident, $role:ident($($tool:tt)*);)*) => {
        match $method {
            $($wire => $crate::Handler::<$owner, _, $params, $result, _>::run(<$owner>::$handler, $this, $ctx, $value).await,)*
            _ => Err($crate::RpcError::method_not_found($method)),
        }
    };
}
