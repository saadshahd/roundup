use std::borrow::Cow;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use bytes::Bytes;

use async_trait::async_trait;
use contracts::{Actor, Event, EventData, SubscribeParams, Verb};
use provenance::Touches;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use tokio::sync::broadcast;

use crate::error::RpcError;

pub const EVENT_WINDOW: u64 = 10_000;

pub trait EventLog: Send + Sync {
    fn append(&self, event: &Event) -> Result<u64, RpcError>;
    fn read(&self, after: u64, limit: usize) -> Result<Vec<(u64, Bytes)>, RpcError>;
    fn bounds(&self) -> Result<(u64, u64), RpcError>;
    fn append_encoded(&self, event: &Event, _json: &Bytes) -> Result<u64, RpcError> {
        self.append(event)
    }
    fn flush(&self) -> Result<(), RpcError> {
        Ok(())
    }
}

const FRAME_HEAD: &[u8] = br#"{"jsonrpc":"2.0","method":"event","params":"#;

const SEQ_HEAD: &[u8] = br#"{"seq":"#;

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

type HoldRailChanged = Box<dyn Fn(&Actor) -> bool + Send + Sync>;

struct Shared {
    rail_hold: OnceLock<HoldRailChanged>,
    sender: broadcast::Sender<Published>,
    log: Option<Arc<dyn EventLog>>,
    order: Mutex<Option<u64>>,
    flushing: AtomicBool,
    dirty: AtomicBool,
}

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
    pub fn new() -> Self {
        Self::build(None)
    }

    pub fn with_log(log: Arc<dyn EventLog>) -> Self {
        Self::build(Some(log))
    }

    fn build(log: Option<Arc<dyn EventLog>>) -> Self {
        let capacity = 1024_usize.next_power_of_two();
        Self {
            shared: Arc::new(Shared {
                rail_hold: OnceLock::new(),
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

    pub fn receiver_count(&self) -> usize {
        self.shared.sender.receiver_count()
    }

    pub fn capacity(&self) -> usize {
        self.capacity
    }

    /// RWE1: `hold` takes each `rail.changed` and sends it with `send_now` once `rail.tree` lists
    /// what it announces; it answers false for one to send at once. The first `hold` stays.
    pub fn hold_rail_changed(&self, hold: impl Fn(&Actor) -> bool + Send + Sync + 'static) {
        let _ = self.shared.rail_hold.set(Box::new(hold));
    }

    pub fn emit(&self, actor: Actor, data: EventData) {
        if matches!(data, EventData::RailChanged)
            && self.shared.rail_hold.get().is_some_and(|hold| hold(&actor))
        {
            return;
        }
        self.send_now(actor, data);
    }

    /// Sends an Event past the `rail.changed` hold.
    pub fn send_now(&self, actor: Actor, data: EventData) {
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

const CHUNK: usize = 256;

pub struct Subscription {
    log: Option<Arc<dyn EventLog>>,
    live: broadcast::Receiver<Published>,
    last: u64,
    replay_end: u64,
    backlog: VecDeque<Published>,
    names: Option<Vec<String>>,
}

impl Subscription {
    pub fn head(&self) -> u64 {
        self.replay_end
    }

    pub async fn next(&mut self) -> Option<Event> {
        loop {
            match self.next_published().await?.into_event() {
                Ok(event) => return Some(event),
                Err(err) => log::warn!("rpc: a saved Event was skipped: {}", err.message),
            }
        }
    }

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
                Err(broadcast::error::RecvError::Lagged(_)) => {
                    let end = self.log.as_ref().and_then(|l| l.bounds().ok()).map(|b| b.1);
                    self.fill(end.unwrap_or(self.last));
                }
                Err(broadcast::error::RecvError::Closed) => return None,
            }
        }
    }

    fn fill(&mut self, until: u64) {
        if let Err(err) = self.read_log(until) {
            log::warn!("rpc: the event log was not read: {}", err.message);
        }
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

pub struct Ctx {
    pub actor: Actor,
    pub bus: Bus,
    pub touches: Arc<Touches>,
}

impl Ctx {
    pub fn touch(&self, verb: Verb, item: &str) -> Result<(), RpcError> {
        self.touches
            .record(&self.actor, verb, item)
            .map_err(RpcError::internal)
    }

    pub fn emit(&self, data: EventData) {
        self.bus.emit(self.actor.clone(), data);
    }
}

pub enum Reply {
    Value(Value),
    Json(String),
}

#[async_trait]
pub trait Module: Send + Sync {
    fn namespaces(&self) -> &'static [&'static str];

    async fn call(&self, ctx: &Ctx, method: &str, params: Value) -> Result<Value, RpcError>;

    async fn call_reply(&self, ctx: &Ctx, method: &str, params: Value) -> Result<Reply, RpcError> {
        self.call(ctx, method, params).await.map(Reply::Value)
    }

    fn revision(&self) -> Option<u64> {
        None
    }
}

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

pub fn json<T: Serialize>(value: &T) -> Result<Reply, RpcError> {
    serde_json::to_string(value)
        .map(Reply::Json)
        .map_err(RpcError::internal)
}

pub fn reply<T: Serialize>(value: &T) -> Result<Value, RpcError> {
    serde_json::to_value(value).map_err(RpcError::internal)
}

pub struct WithParams;
pub struct CtxOnly;

pub trait Declared<R> {}

impl<R> Declared<R> for R {}

#[allow(async_fn_in_trait)]
pub trait Handler<S, C, P, R, M> {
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
