use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::process::{Child, Command};
use tokio::sync::{mpsc, oneshot};

use crate::error::{Error, Result, RpcError};
use crate::stream::{CHANNEL_QUEUE, Stream, Streams, deliver, streams};
use crate::types::{Ev, Event, Hello, Machine};
use crate::wire::{CLOSE, DATA, RESIZE, frame, read_frame};

/// The protocol generation roundup speaks and pins.
pub const GENERATION: u64 = 1;
/// CH7077g: the oldest herdr-core this build runs on, the version of `schema/herdr-core-*.json`.
pub const MIN_CORE: &str = "0.1.21";
/// What the remote shell runs for `connect_ssh`.
const REMOTE_CONNECT: &str = "env -i PATH=\"$PATH\" HOME=\"$HOME\" USER=\"$USER\" LOGNAME=\"$LOGNAME\" SHELL=\"$SHELL\" LANG=\"${LANG:-C.UTF-8}\" herdr-core connect";
/// Exit status of a shell that finds no `herdr-core` on its PATH.
const NOT_FOUND_EXIT: i32 = 127;

const SLOT_BITS: u32 = 20;
const SLOT_MASK: u64 = (1 << SLOT_BITS) - 1;

struct Call {
    id: u64,
    reply: oneshot::Sender<Value>,
    /// Attach calls: the reader opens the reply's channel for the sender before any later frame.
    claim: Option<mpsc::Sender<Ev>>,
}

/// Waiting calls by slot; the id's low bits are its slot. `closed` is set once the reader has cleared them.
#[derive(Default)]
struct Waiting {
    closed: bool,
    slots: Vec<Option<Call>>,
    free: Vec<usize>,
}

impl Waiting {
    fn vacant(&mut self) -> usize {
        while let Some(at) = self.free.pop() {
            if self.slots.get(at).is_some_and(Option::is_none) {
                return at;
            }
        }
        self.slots.len()
    }

    fn put(&mut self, id: u64, call: Call) {
        let at = (id & SLOT_MASK) as usize;
        if self.slots.len() <= at {
            self.slots.resize_with(at + 1, || None);
        }
        if let Some(cell) = self.slots.get_mut(at) {
            *cell = Some(call);
        }
    }

    fn take(&mut self, id: u64) -> Option<Call> {
        let at = (id & SLOT_MASK) as usize;
        let cell = self.slots.get_mut(at)?;
        if cell.as_ref()?.id != id {
            return None;
        }
        self.free.push(at);
        cell.take()
    }

    fn clear(&mut self) {
        self.slots.clear();
        self.free.clear();
    }
}

type Pending = Arc<Mutex<Waiting>>;

/// The waiting calls hold no invariant a panicking holder could break, so a poisoned lock is used as is.
fn locked(pending: &Pending) -> std::sync::MutexGuard<'_, Waiting> {
    pending
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Whether a core of `version` is at least [`MIN_CORE`]; a pre-release counts as its release.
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

/// Whether `e` says the pipe to the core is gone: it ended before any answer, or a write found it shut.
fn pipe_gone(e: &Error) -> bool {
    match e {
        Error::Closed => true,
        Error::Io(io) => io.kind() == std::io::ErrorKind::BrokenPipe,
        _ => false,
    }
}

/// The JSON-RPC request for `method`. A test build refuses `params` the pinned schema does not allow
/// (MC72), as the core would.
fn request(id: u64, method: &str, params: Value) -> Result<Value> {
    #[cfg(feature = "test-support")]
    crate::schema::check(method, &params)?;
    Ok(json!({"jsonrpc":"2.0","id":id,"method":method,"params":params}))
}

/// One framed connection to a herdr-core. Requests match by id; events go to [`Conn::events`].
pub struct Conn {
    out: mpsc::UnboundedSender<Vec<u8>>,
    credit: mpsc::UnboundedSender<Vec<u8>>,
    pending: Pending,
    next: AtomicU64,
    timeout: Duration,
    pub hello: Hello,
    events: Option<mpsc::UnboundedReceiver<Event>>,
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) channels: Streams,
    _child: Option<Child>,
    machines: Mutex<Listed>,
}

/// OC8734a: the core's last Machine list as it answered, and the revision that list holds.
#[derive(Default)]
struct Listed {
    revision: u64,
    list: Option<Value>,
}

/// One counter for every connection, so a revision a new connection hands out never equals one an
/// earlier connection handed out.
static REVISIONS: AtomicU64 = AtomicU64::new(1);

impl Conn {
    /// A core on this machine: `herdr-core connect` from PATH.
    pub async fn connect_local(timeout: Duration) -> Result<Conn> {
        let mut cmd = Command::new("herdr-core");
        cmd.arg("connect");
        Self::spawn(cmd, timeout).await
    }

    /// `ssh <host> herdr-core connect`, through the user's own ssh config. The core inherits the
    /// environment of the session that starts it and gives it to every terminal, so it starts from
    /// `env -i` with only the names a program finds itself by (MC16); the remote shell fills them in.
    pub async fn connect_ssh(host: &str, timeout: Duration) -> Result<Conn> {
        let mut cmd = Command::new("ssh");
        cmd.args(["-T", "-o", "BatchMode=yes", "--", host, REMOTE_CONNECT]);
        Self::spawn(cmd, timeout).await
    }

    /// True once the pipe to the core is gone: every later call fails with `Closed`.
    pub fn is_closed(&self) -> bool {
        locked(&self.pending).closed
    }

    /// Run `cmd` as the core's pipe and say hello over it.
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
                conn._child = Some(child);
                Ok(conn)
            }
            // A core that exits before hello is written breaks the pipe; one that exits after it
            // ends the reply. Which comes first is the scheduler's, so both read the exit status.
            Err(e) if pipe_gone(&e) => {
                Err(match tokio::time::timeout(timeout, child.wait()).await {
                    Ok(Ok(s)) if s.code() == Some(NOT_FOUND_EXIT) => Error::Missing,
                    _ => Error::Closed,
                })
            }
            Err(e) => Err(e),
        }
    }

    /// Say hello over an open pipe and switch it to frames.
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
            match reader.read_line(&mut reply).await? {
                0 => Err(Error::Closed),
                _ => Ok(reply),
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

        let (out, mut out_rx) = mpsc::unbounded_channel::<Vec<u8>>();
        let (credit, mut credit_rx) = mpsc::unbounded_channel::<Vec<u8>>();
        let (events_tx, events) = mpsc::unbounded_channel();
        let pending: Pending = Default::default();
        tokio::spawn(async move {
            loop {
                // Typed input, resizes and calls go ahead of the credit a flood's frames return.
                let bytes = tokio::select! {
                    biased;
                    Some(bytes) = out_rx.recv() => bytes,
                    Some(bytes) = credit_rx.recv() => bytes,
                    else => break,
                };
                if writer.write_all(&bytes).await.is_err() || writer.flush().await.is_err() {
                    break;
                }
            }
        });
        let waiting = pending.clone();
        let channels: Streams = Default::default();
        let routed = channels.clone();
        let credit_back = credit.clone();
        tokio::spawn(async move {
            let mut payload = Vec::new();
            while let Ok((channel, kind)) = read_frame(&mut reader, &mut payload).await {
                if channel != 0 {
                    match kind {
                        DATA => {
                            // The credit goes back when the viewer takes the frame (TF8931c).
                            deliver(&routed, channel, Ev::Data(payload.to_vec()), &credit_back);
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
            // Pipe gone: dropping the senders fails every waiter with `Closed`.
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
            _child: None,
            machines: Mutex::default(),
        })
    }

    /// The event receiver; present once.
    pub fn events(&mut self) -> Option<mpsc::UnboundedReceiver<Event>> {
        self.events.take()
    }

    /// Wait for the answer to `id`; `Closed` once the reader has cleared `pending`.
    #[cfg(test)]
    pub(crate) fn register(&self, id: u64) -> Result<oneshot::Receiver<Value>> {
        let (reply, rx) = oneshot::channel();
        let mut w = locked(&self.pending);
        if w.closed {
            return Err(Error::Closed);
        }
        w.put(
            id,
            Call {
                id,
                reply,
                claim: None,
            },
        );
        Ok(rx)
    }

    fn enlist(&self, claim: Option<mpsc::Sender<Ev>>) -> Result<(u64, oneshot::Receiver<Value>)> {
        let (reply, rx) = oneshot::channel();
        let mut w = locked(&self.pending);
        if w.closed {
            return Err(Error::Closed);
        }
        let id = (self.next.fetch_add(1, Ordering::SeqCst) << SLOT_BITS) | w.vacant() as u64;
        w.put(id, Call { id, reply, claim });
        Ok((id, rx))
    }

    /// Send a request and return its `result`; the core's error object becomes [`Error::Rpc`].
    pub async fn call(&self, method: &str, params: Value) -> Result<Value> {
        self.call_claiming(method, params, None).await
    }

    /// [`Conn::call`], with `claim` made the live reader of the reply's channel by the reader task.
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

    /// `terminal.attach` as the viewer that sets the size, with `history` lines of scrollback in the
    /// first repaint. Returns the terminal's channel.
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

    /// `machine.list`: herdr-core's list, as it answers.
    pub async fn machine_list(&self) -> Result<Vec<Machine>> {
        Ok(self.machine_list_since(None).await?.1.unwrap_or_default())
    }

    /// OC8734a: the revision of the Machine list: it moves when the core answers a list that
    /// differs from its last answer and when `machine_add` or `machine_rm` succeed, and a read
    /// that finds the same list leaves it.
    pub fn machines_revision(&self) -> u64 {
        self.machines_seen().revision
    }

    /// `machine.list` with its revision; the Machines come with it unless `seen` is that revision,
    /// so a caller that holds them reads none (OC8734b).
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

    /// `machine.add` for the ssh `target`; returns the core's answer.
    pub async fn machine_add(&self, target: &str) -> Result<Value> {
        let added = self.call("machine.add", json!({"target": target})).await?;
        self.machines_written();
        Ok(added)
    }

    /// `machine.rm` for a listed `machine` name: herdr-core forgets the machine.
    pub async fn machine_rm(&self, machine: &str) -> Result<Value> {
        let removed = self.call("machine.rm", json!({"machine": machine})).await?;
        self.machines_written();
        Ok(removed)
    }
}

/// U7029: the viewer facts herdr-core answers display queries from. A zero `cell` makes its
/// `CSI 14 t` and `CSI 16 t` replies zero, which a program reads as "size unknown" and stays on
/// cell mouse reports; the App's xterm, not herdr-core, holds the real cell size.
pub fn display() -> Value {
    json!({"cell": [0, 0]})
}
