#![allow(clippy::disallowed_methods)]
use std::any::Any;
use std::path::Path;
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bytes::BytesMut;
use serde_json::{Value, json};
use slab::Slab;
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::net::UnixStream;
use tokio::process::Command;
use tokio::sync::{mpsc, oneshot};

use crate::error::{Error, Result, RpcError};
use crate::stream::{CHANNEL_QUEUE, Stream, Streams, deliver, streams};
use crate::types::{Ev, Event, Hello, Machine};
use crate::wire::{CLOSE, CREDIT_FRAME, DATA, Frame, RESIZE, frame, read_frame};

pub const GENERATION: u64 = 1;
pub const MIN_CORE: &str = "0.1.21";
const REMOTE_CONNECT: &str = "env -i PATH=\"$PATH\" HOME=\"$HOME\" USER=\"$USER\" LOGNAME=\"$LOGNAME\" SHELL=\"$SHELL\" LANG=\"${LANG:-C.UTF-8}\" herdr-core connect";
const NOT_FOUND_EXIT: i32 = 127;

const SLOT_BITS: u32 = 20;
const SLOT_MASK: u64 = (1 << SLOT_BITS) - 1;

struct Call {
    id: u64,
    reply: oneshot::Sender<Value>,
    claim: Option<mpsc::Sender<Ev>>,
}

#[derive(Default)]
struct Waiting {
    closed: bool,
    slots: Slab<Call>,
}

impl Waiting {
    fn enlist(
        &mut self,
        counter: u64,
        reply: oneshot::Sender<Value>,
        claim: Option<mpsc::Sender<Ev>>,
    ) -> u64 {
        let entry = self.slots.vacant_entry();
        let id = (counter << SLOT_BITS) | entry.key() as u64;
        entry.insert(Call { id, reply, claim });
        id
    }

    fn take(&mut self, id: u64) -> Option<Call> {
        let at = (id & SLOT_MASK) as usize;
        if self.slots.get(at)?.id != id {
            return None;
        }
        self.slots.try_remove(at)
    }

    fn clear(&mut self) {
        self.slots.clear();
    }
}

type Pending = Arc<Mutex<Waiting>>;

fn locked(pending: &Pending) -> std::sync::MutexGuard<'_, Waiting> {
    pending
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn runs_on(version: &str) -> bool {
    let triple = |v: &semver::Version| (v.major, v.minor, v.patch);
    match (
        semver::Version::parse(version),
        semver::Version::parse(MIN_CORE),
    ) {
        (Ok(found), Ok(min)) => triple(&found) >= triple(&min),
        _ => false,
    }
}

fn pipe_gone(e: &Error) -> bool {
    match e {
        Error::Closed => true,
        Error::Io(io) => matches!(
            io.kind(),
            std::io::ErrorKind::BrokenPipe | std::io::ErrorKind::ConnectionReset
        ),
        _ => false,
    }
}

fn no_server(e: &Error) -> bool {
    match e {
        Error::Socket(_, io) => matches!(
            io.kind(),
            std::io::ErrorKind::NotFound | std::io::ErrorKind::ConnectionRefused
        ),
        e => pipe_gone(e),
    }
}

struct Hangup(std::os::unix::net::UnixStream);

impl Drop for Hangup {
    fn drop(&mut self) {
        let _ = self.0.shutdown(std::net::Shutdown::Both);
    }
}

fn request(id: u64, method: &str, params: Value) -> Result<Value> {
    #[cfg(feature = "test-support")]
    crate::schema::check(method, &params)?;
    Ok(json!({"jsonrpc":"2.0","id":id,"method":method,"params":params}))
}

pub struct Conn {
    out: mpsc::UnboundedSender<Frame>,
    credit: mpsc::UnboundedSender<[u8; CREDIT_FRAME]>,
    pending: Pending,
    next: AtomicU64,
    timeout: Duration,
    pub hello: Hello,
    events: Option<mpsc::UnboundedReceiver<Event>>,
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) channels: Streams,
    _peer: Box<dyn Any + Send + Sync>,
    machines: Mutex<Listed>,
}

#[derive(Default)]
struct Listed {
    revision: u64,
    list: Option<Value>,
}

static REVISIONS: AtomicU64 = AtomicU64::new(1);

impl Conn {
    pub async fn connect_local(timeout: Duration) -> Result<Conn> {
        let mut cmd = Command::new("herdr-core");
        cmd.arg("connect");
        Self::spawn(cmd, timeout).await
    }

    pub async fn connect_ssh(host: &str, timeout: Duration) -> Result<Conn> {
        let mut cmd = Command::new("ssh");
        cmd.args(["-T", "-o", "BatchMode=yes", "--", host, REMOTE_CONNECT]);
        Self::spawn(cmd, timeout).await
    }

    pub async fn local(socket: &Path, start: Command, timeout: Duration) -> Result<Conn> {
        match Self::dial(socket, timeout).await {
            Err(e) if no_server(&e) => {
                let _started = Self::spawn(start, timeout).await?;
                Self::dial(socket, timeout).await
            }
            dialled => dialled,
        }
    }

    async fn dial(socket: &Path, timeout: Duration) -> Result<Conn> {
        let refused = |e| Error::Socket(socket.display().to_string(), e);
        let stream = UnixStream::connect(socket)
            .await
            .and_then(UnixStream::into_std)
            .map_err(refused)?;
        let hangup = Hangup(stream.try_clone()?);
        let (reader, writer) = UnixStream::from_std(stream)?.into_split();
        let mut conn = Self::over(reader, writer, timeout).await?;
        conn._peer = Box::new(hangup);
        Ok(conn)
    }

    pub fn is_closed(&self) -> bool {
        locked(&self.pending).closed
    }

    pub async fn spawn(mut cmd: Command, timeout: Duration) -> Result<Conn> {
        let mut child = cmd
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .map_err(|e| match e.kind() {
                std::io::ErrorKind::NotFound => Error::Missing,
                _ => Error::Io(e),
            })?;
        let stdin = child.stdin.take().ok_or(Error::Closed)?;
        let stdout = child.stdout.take().ok_or(Error::Closed)?;
        match Self::over(stdout, stdin, timeout).await {
            Ok(mut conn) => {
                conn._peer = Box::new(child);
                Ok(conn)
            }
            Err(e) if pipe_gone(&e) => {
                Err(match tokio::time::timeout(timeout, child.wait()).await {
                    Ok(Ok(s)) if s.code() == Some(NOT_FOUND_EXIT) => Error::Missing,
                    _ => Error::Closed,
                })
            }
            Err(e) => Err(e),
        }
    }

    pub async fn over<R, W>(reader: R, mut writer: W, timeout: Duration) -> Result<Conn>
    where
        R: AsyncRead + Unpin + Send + 'static,
        W: AsyncWrite + Unpin + Send + 'static,
    {
        let mut reader = BufReader::new(reader);
        let hello = request(0, "hello", json!({"generation":GENERATION,"framed":true}))?;
        let mut line = serde_json::to_vec(&hello).map_err(|e| Error::Protocol(e.to_string()))?;
        line.push(b'\n');
        let say = async {
            writer.write_all(&line).await?;
            writer.flush().await?;
            let mut reply = String::new();
            reader.read_line(&mut reply).await?;
            match reply.ends_with('\n') {
                true => Ok(reply),
                false => Err(Error::Closed),
            }
        };
        let reply = tokio::time::timeout(timeout, say)
            .await
            .map_err(|_| Error::TimedOut)??;
        let msg: Value =
            serde_json::from_str(&reply).map_err(|e| Error::Protocol(e.to_string()))?;
        if let Some(e) = msg.get("error") {
            let e = RpcError::from_value(e);
            return Err(if e.kind == "unsupported_generation" {
                Error::Refused(e)
            } else {
                Error::Rpc(e)
            });
        }
        let hello: Hello =
            serde_json::from_value(msg.get("result").cloned().unwrap_or(Value::Null))
                .map_err(|e| Error::Protocol(e.to_string()))?;
        if hello.generation != GENERATION {
            let message = format!("core answered generation {}", hello.generation);
            return Err(Error::Refused(RpcError {
                code: 0,
                message,
                kind: "unsupported_generation".into(),
                hint: format!("roundup speaks generation {GENERATION}"),
            }));
        }
        if !runs_on(&hello.version) {
            return Err(Error::TooOld(hello.version));
        }

        let (out, mut out_rx) = mpsc::unbounded_channel::<Frame>();
        let (credit, mut credit_rx) = mpsc::unbounded_channel::<[u8; CREDIT_FRAME]>();
        let (events_tx, events) = mpsc::unbounded_channel();
        let pending: Pending = Default::default();
        tokio::spawn(async move {
            loop {
                let written = tokio::select! {
                    biased;
                    Some(bytes) = out_rx.recv() => writer.write_all(&bytes).await,
                    Some(bytes) = credit_rx.recv() => writer.write_all(&bytes).await,
                    else => break,
                };
                if written.is_err() || writer.flush().await.is_err() {
                    break;
                }
            }
        });
        let waiting = pending.clone();
        let channels: Streams = Default::default();
        let routed = channels.clone();
        let credit_back = credit.clone();
        tokio::spawn(async move {
            let mut payload = BytesMut::new();
            while let Ok((channel, kind)) = read_frame(&mut reader, &mut payload).await {
                if channel != 0 {
                    match kind {
                        DATA => {
                            deliver(
                                &routed,
                                channel,
                                Ev::Data(payload.split().freeze()),
                                &credit_back,
                            );
                        }
                        RESIZE => {
                            if let [c0, c1, r0, r1] = payload[..] {
                                deliver(
                                    &routed,
                                    channel,
                                    Ev::Resize(
                                        u16::from_le_bytes([c0, c1]),
                                        u16::from_le_bytes([r0, r1]),
                                    ),
                                    &credit_back,
                                );
                            }
                        }
                        CLOSE => {
                            let reason = serde_json::from_slice(&payload).unwrap_or(Value::Null);
                            deliver(&routed, channel, Ev::Close(reason), &credit_back);
                        }
                        _ => {}
                    }
                    continue;
                }
                if kind != DATA {
                    continue;
                }
                let Ok(msg) = serde_json::from_slice::<Value>(&payload) else {
                    continue;
                };
                if let Some(id) = msg.get("id").and_then(Value::as_u64) {
                    let (call, claim) = match locked(&waiting).take(id) {
                        Some(Call { reply, claim, .. }) => (Some(reply), claim),
                        None => (None, None),
                    };
                    if let Some(tx) = claim {
                        let channel = msg
                            .pointer("/result/channel")
                            .and_then(Value::as_u64)
                            .and_then(|c| u32::try_from(c).ok());
                        if let Some(channel) = channel {
                            let mut state = streams(&routed);
                            state.open(channel, tx, credit_back.clone());
                        }
                    }
                    if let Some(tx) = call {
                        let _ = tx.send(msg);
                    }
                } else if let Some(method) = msg.get("method").and_then(Value::as_str) {
                    let _ = events_tx.send(Event {
                        method: method.to_owned(),
                        params: msg.get("params").cloned().unwrap_or(Value::Null),
                    });
                }
            }
            let mut w = locked(&waiting);
            w.closed = true;
            w.clear();
            drop(w);
            let gone = serde_json::json!({"reason":"connection_lost"});
            let mut state = streams(&routed);
            state.orphans.clear();
            state.orphan_bytes = 0;
            for (_, pump) in state.live.drain() {
                let _ = pump.send(Ev::Close(gone.clone()));
            }
        });
        Ok(Conn {
            out,
            credit,
            pending,
            next: AtomicU64::new(1),
            timeout,
            hello,
            events: Some(events),
            channels,
            _peer: Box::new(()),
            machines: Mutex::default(),
        })
    }

    pub fn events(&mut self) -> Option<mpsc::UnboundedReceiver<Event>> {
        self.events.take()
    }

    #[cfg(test)]
    pub(crate) fn register(&self) -> Result<oneshot::Receiver<Value>> {
        self.enlist(None).map(|(_, rx)| rx)
    }

    fn enlist(&self, claim: Option<mpsc::Sender<Ev>>) -> Result<(u64, oneshot::Receiver<Value>)> {
        let (reply, rx) = oneshot::channel();
        let mut w = locked(&self.pending);
        if w.closed {
            return Err(Error::Closed);
        }
        let id = w.enlist(self.next.fetch_add(1, Ordering::SeqCst), reply, claim);
        Ok((id, rx))
    }

    pub async fn call(&self, method: &str, params: Value) -> Result<Value> {
        self.call_claiming(method, params, None).await
    }

    pub(crate) async fn listed_call(&self, method: &str, params: Value) -> Result<Value> {
        if !self
            .hello
            .methods
            .iter()
            .any(|m| m.as_str() == Some(method))
        {
            return Err(Error::NoMethod(method.to_owned()));
        }
        self.call(method, params).await
    }

    async fn call_claiming(
        &self,
        method: &str,
        params: Value,
        claim: Option<mpsc::Sender<Ev>>,
    ) -> Result<Value> {
        let (id, rx) = self.enlist(claim)?;
        let sent = request(id, method, params)
            .and_then(|r| serde_json::to_vec(&r).map_err(|e| Error::Protocol(e.to_string())));
        let body = match sent {
            Ok(body) => body,
            Err(e) => {
                locked(&self.pending).take(id);
                return Err(e);
            }
        };
        if self.out.send(frame(0, DATA, &body)).is_err() {
            locked(&self.pending).take(id);
            return Err(Error::Closed);
        }
        let msg = match tokio::time::timeout(self.timeout, rx).await {
            Err(_) => {
                locked(&self.pending).take(id);
                return Err(Error::TimedOut);
            }
            Ok(Err(_)) => return Err(Error::Closed),
            Ok(Ok(msg)) => msg,
        };
        match msg.get("error") {
            Some(e) => Err(Error::Rpc(RpcError::from_value(e))),
            None => Ok(msg.get("result").cloned().unwrap_or(Value::Null)),
        }
    }

    pub async fn attach(
        &self,
        terminal: &str,
        cols: u16,
        rows: u16,
        history: u32,
    ) -> Result<Stream> {
        let (tx, rx) = mpsc::channel(CHANNEL_QUEUE);
        let reply = self
            .call_claiming(
                "terminal.attach",
                json!({"terminal":terminal,"cols":cols,"rows":rows,"history":history,"display":display()}),
                Some(tx),
            )
            .await?;
        let channel = reply
            .get("channel")
            .and_then(Value::as_u64)
            .and_then(|c| u32::try_from(c).ok())
            .ok_or_else(|| Error::Protocol("terminal.attach: no channel".into()))?;
        Ok(Stream {
            channel,
            rx,
            out: self.out.clone(),
            credit: self.credit.clone(),
        })
    }

    pub async fn machine_list(&self) -> Result<Vec<Machine>> {
        Ok(self.machine_list_since(None).await?.1.unwrap_or_default())
    }

    pub fn machines_revision(&self) -> u64 {
        self.machines_seen().revision
    }

    pub async fn machine_list_since(
        &self,
        seen: Option<u64>,
    ) -> Result<(u64, Option<Vec<Machine>>)> {
        let reply = self.call("machine.list", json!({})).await?;
        let list = match reply {
            Value::Object(mut o) => o.remove("machines").unwrap_or(Value::Null),
            other => other,
        };
        let revision = {
            let mut listed = self.machines_seen();
            if listed.list.as_ref() != Some(&list) {
                listed.revision = REVISIONS.fetch_add(1, Ordering::SeqCst);
                listed.list = Some(list.clone());
            }
            listed.revision
        };
        if seen == Some(revision) {
            return Ok((revision, None));
        }
        let machines = serde_json::from_value(list)
            .map_err(|e| Error::Protocol(format!("machine.list: {e}")))?;
        Ok((revision, Some(machines)))
    }

    fn machines_seen(&self) -> std::sync::MutexGuard<'_, Listed> {
        self.machines
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn machines_written(&self) {
        let mut listed = self.machines_seen();
        listed.revision = REVISIONS.fetch_add(1, Ordering::SeqCst);
        listed.list = None;
    }

    pub async fn machine_add(&self, target: &str) -> Result<Value> {
        let added = self.call("machine.add", json!({"target": target})).await?;
        self.machines_written();
        Ok(added)
    }

    pub async fn machine_rm(&self, machine: &str) -> Result<Value> {
        let removed = self.call("machine.rm", json!({"machine": machine})).await?;
        self.machines_written();
        Ok(removed)
    }
}

pub fn display() -> Value {
    json!({"cell": [0, 0]})
}
