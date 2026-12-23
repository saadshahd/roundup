#![allow(clippy::disallowed_methods)]
use std::collections::HashMap;
use std::io;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use contracts::Event;
use contracts::terminal::{OutputEvent, OutputGap};
use serde::Serialize;
use serde_json::{Value, json};
use tokio::io::{AsyncBufRead, AsyncWriteExt, BufReader};
use tokio::net::UnixStream;
use tokio::net::unix::OwnedWriteHalf;
use tokio::sync::{broadcast, mpsc, oneshot};

use crate::error::{RpcError, code};
use crate::output_frame::{self, Chunk, Incoming};

mod frame;

#[derive(Clone, Debug)]
pub enum OutputFrame {
    Bytes(OutputEvent),
    Gap(OutputGap),
}

#[derive(Debug)]
pub enum BinaryFrame {
    Bytes(Chunk),
    Gap(OutputGap),
}

const BINARY_FRAMES: usize = 64;

type Waiter = oneshot::Sender<Result<Value, RpcError>>;

#[derive(Default)]
struct Shared {
    pending: HashMap<u64, Waiter>,
    closed: bool,
    output: Option<broadcast::Sender<OutputFrame>>,
    binary: Option<mpsc::Sender<BinaryFrame>>,
}

type State = Arc<Mutex<Shared>>;

pub struct Client {
    writer: tokio::sync::Mutex<OwnedWriteHalf>,
    state: State,
    next_id: AtomicU64,
    events: mpsc::UnboundedReceiver<Event>,
    requests: Option<mpsc::UnboundedReceiver<Value>>,
    reader: Option<tokio::task::JoinHandle<()>>,
}

impl Client {
    pub async fn connect(socket: &Path) -> io::Result<Self> {
        Ok(Self::from_stream(UnixStream::connect(socket).await?))
    }

    pub fn from_stream(stream: UnixStream) -> Self {
        let (read, writer) = stream.into_split();
        let state = State::default();
        let (event_tx, events) = mpsc::unbounded_channel();
        let (request_tx, requests) = mpsc::unbounded_channel();
        let reader = tokio::spawn(read_loop(
            BufReader::new(read),
            Arc::clone(&state),
            event_tx,
            request_tx,
        ));
        Self {
            writer: tokio::sync::Mutex::new(writer),
            state,
            next_id: AtomicU64::new(1),
            events,
            requests: Some(requests),
            reader: Some(reader),
        }
    }

    pub fn take_requests(&mut self) -> Option<mpsc::UnboundedReceiver<Value>> {
        self.requests.take()
    }

    pub async fn reply(&self, line: &Value) -> Result<(), RpcError> {
        self.writer
            .lock()
            .await
            .write_all(format!("{line}\n").as_bytes())
            .await
            .map_err(|err| RpcError::internal(format!("the answer was not sent: {err}")))
    }

    pub fn take_output(&mut self) -> Option<broadcast::Receiver<OutputFrame>> {
        let mut state = self.state.lock().ok()?;
        if state.closed || state.output.is_some() || state.binary.is_some() {
            return None;
        }
        let (sender, receiver) = broadcast::channel(64);
        state.output = Some(sender);
        Some(receiver)
    }

    pub fn take_binary_output(&mut self) -> Option<mpsc::Receiver<BinaryFrame>> {
        let mut state = self.state.lock().ok()?;
        if state.closed || state.output.is_some() || state.binary.is_some() {
            return None;
        }
        let (sender, receiver) = mpsc::channel(BINARY_FRAMES);
        state.binary = Some(sender);
        Some(receiver)
    }

    pub async fn request(&self, method: &str, params: impl Serialize) -> Result<Value, RpcError> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = oneshot::channel();
        reserve(&self.state, id, tx)?;
        let line = json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params });
        if let Err(err) = self
            .writer
            .lock()
            .await
            .write_all(format!("{line}\n").as_bytes())
            .await
        {
            self.state
                .lock()
                .map_err(RpcError::internal)?
                .pending
                .remove(&id);
            return Err(RpcError::internal(format!(
                "the request was not sent: {err}"
            )));
        }
        match rx.await {
            Ok(outcome) => outcome,
            Err(_) => Err(RpcError::unknown_outcome(
                "the connection closed before the reply; the Daemon may have run the call",
            )),
        }
    }

    pub async fn next_event(&mut self) -> Option<Event> {
        self.events.recv().await
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        if let Some(reader) = self.reader.take() {
            reader.abort();
        }
        mark_closed(&self.state);
    }
}

fn reserve(state: &State, id: u64, tx: Waiter) -> Result<(), RpcError> {
    let mut state = state.lock().map_err(RpcError::internal)?;
    if state.closed {
        return Err(RpcError::not_sent(
            "the connection is already closed; the request was not sent",
        ));
    }
    state.pending.insert(id, tx);
    Ok(())
}

fn mark_closed(state: &State) {
    if let Ok(mut state) = state.lock() {
        state.closed = true;
        state.pending.clear();
        state.output.take();
        state.binary.take();
    }
}

async fn read_loop(
    mut reader: impl AsyncBufRead + Unpin,
    state: State,
    events: mpsc::UnboundedSender<Event>,
    requests: mpsc::UnboundedSender<Value>,
) {
    let mut line = Vec::new();
    loop {
        match output_frame::read(&mut reader, &mut line).await {
            Ok(Incoming::Line) => {}
            Ok(Incoming::Output(chunk)) => {
                let sender = state
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .binary
                    .clone();
                if let Some(sender) = sender
                    && sender.send(BinaryFrame::Bytes(chunk)).await.is_err()
                {
                    break;
                }
                tokio::task::yield_now().await;
                continue;
            }
            Ok(Incoming::Closed) | Err(_) => break,
        }
        let Ok(frame::Parsed(mut frame)) = serde_json::from_slice::<frame::Parsed>(&line) else {
            log::warn!("rpc: dropped a frame that is not JSON");
            continue;
        };
        let method = frame.get("method");
        let is_output = method == Some(&Value::from("terminal.output"));
        let is_gap = method == Some(&Value::from("terminal.gap"));
        let is_event = method == Some(&Value::from("event"));
        let is_closed = method == Some(&Value::from("action.closed"));
        let is_request =
            method.is_some_and(Value::is_string) && frame.get("id").is_some_and(Value::is_u64);
        if is_output || is_gap {
            let params = frame.get_mut("params").map_or(Value::Null, Value::take);
            let binary = state
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .binary
                .clone();
            if let (Some(sender), false) = (binary, is_output) {
                if let Ok(gap) = serde_json::from_value(params)
                    && sender.send(BinaryFrame::Gap(gap)).await.is_err()
                {
                    break;
                }
                tokio::task::yield_now().await;
                continue;
            }
            let parsed = if is_output {
                serde_json::from_value(params).map(OutputFrame::Bytes)
            } else {
                serde_json::from_value(params).map(OutputFrame::Gap)
            };
            match parsed {
                Ok(output) => {
                    if let Some(sender) = &state.lock().unwrap_or_else(|e| e.into_inner()).output {
                        let _ = sender.send(output);
                    }
                }
                Err(err) => {
                    log::warn!("rpc: dropped output that does not match the contract: {err}")
                }
            }
            tokio::task::yield_now().await;
            continue;
        }
        if is_event {
            match serde_json::from_value::<Event>(
                frame.get_mut("params").map_or(Value::Null, Value::take),
            ) {
                Ok(event) => {
                    let _ = events.send(event);
                }
                Err(err) => {
                    log::warn!("rpc: dropped an event that does not match the contract: {err}")
                }
            }
            continue;
        }
        if is_closed || is_request {
            let _ = requests.send(frame);
            continue;
        }
        let Some(id) = frame.get("id").and_then(Value::as_u64) else {
            continue;
        };
        let outcome = match frame.get_mut("error") {
            Some(error) => Err(serde_json::from_value(error.take())
                .unwrap_or_else(|_| RpcError::new(code::INTERNAL, "malformed error reply"))),
            None => Ok(frame.get_mut("result").map_or(Value::Null, Value::take)),
        };
        if let Some(waiter) = state.lock().ok().and_then(|mut s| s.pending.remove(&id)) {
            let _ = waiter.send(outcome);
        }
    }
    mark_closed(&state);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::future::Future;
    use std::time::Duration;

    #[tokio::test]
    async fn c1_a_reservation_made_before_close_is_woken_instead_of_left_pending() {
        let state = State::default();
        let (tx, rx) = oneshot::channel();

        reserve(&state, 1, tx).unwrap();
        mark_closed(&state);

        assert!(state.lock().unwrap().pending.is_empty());
        let outcome = tokio::time::timeout(Duration::from_millis(200), rx)
            .await
            .expect("closing must drop the sender, not strand the waiter forever");
        assert!(
            outcome.is_err(),
            "a dropped sender resolves the receiver as Err, which request() turns into UNKNOWN_OUTCOME"
        );
    }

    #[tokio::test]
    async fn c1_a_reservation_made_after_close_is_refused_instead_of_racing_the_clear() {
        let state = State::default();
        mark_closed(&state);

        let (tx, _rx) = oneshot::channel();
        let err = reserve(&state, 1, tx).unwrap_err();

        assert_eq!(err.code, code::NOT_SENT);
        assert!(state.lock().unwrap().pending.is_empty());
    }

    #[tokio::test]
    async fn a_write_failure_removes_the_reservation_instead_of_leaking_it() {
        let (a, b) = UnixStream::pair().unwrap();
        drop(b);
        let (_read, writer) = a.into_split();
        let (_event_tx, events) = mpsc::unbounded_channel();
        let client = Client {
            writer: tokio::sync::Mutex::new(writer),
            state: State::default(),
            next_id: AtomicU64::new(1),
            events,
            requests: None,
            reader: None,
        };

        let err = client
            .request("daemon.ping", Value::Null)
            .await
            .unwrap_err();

        assert_eq!(err.code, code::INTERNAL);
        assert!(err.message.contains("not sent"), "{}", err.message);
        assert!(
            client.state.lock().unwrap().pending.is_empty(),
            "a failed write must not leak a reservation that nothing will ever remove"
        );
    }

    fn wire(handle: u32, offset: u64, bytes: &[u8]) -> Vec<u8> {
        [&output_frame::head(handle, offset, bytes.len())[..], bytes].concat()
    }

    fn every_byte_value() -> Vec<u8> {
        let mut bytes: Vec<u8> = (0..8192).map(|n| n as u8).collect();
        bytes[0] = 0xc3;
        bytes[8191] = 0xe2;
        bytes
    }

    #[tokio::test]
    async fn tf8931a_output_frame_round_trips_every_byte_value() {
        let bytes = every_byte_value();
        let mut input = wire(7, (1 << 40) + 5, &bytes);
        input.extend_from_slice(b"{\"jsonrpc\":\"2.0\",\"method\":\"terminal.gap\",\"params\":{\"id\":\"1\",\"from\":1,\"to\":2}}\n");
        input.extend(wire(7, 9, b""));
        let (events, _events) = mpsc::unbounded_channel();
        let (requests, _requests) = mpsc::unbounded_channel();
        let state = State::default();
        let (sender, mut frames) = mpsc::channel(BINARY_FRAMES);
        state.lock().unwrap().binary = Some(sender);
        read_loop(&input[..], state, events, requests).await;
        let Some(BinaryFrame::Bytes(chunk)) = frames.recv().await else {
            panic!("the first frame carries bytes")
        };
        assert_eq!((chunk.handle, chunk.offset), (7, (1 << 40) + 5));
        assert_eq!(chunk.bytes, bytes);
        assert!(matches!(frames.recv().await, Some(BinaryFrame::Gap(gap)) if gap.to == 2));
        assert!(
            matches!(frames.recv().await, Some(BinaryFrame::Bytes(chunk)) if chunk.bytes.is_empty())
        );
        assert!(frames.recv().await.is_none());
    }

    #[test]
    fn tf8931b_client_intake_allocates_at_most_once_per_chunk() {
        let bytes = every_byte_value();
        let input = wire(1, 0, &bytes);
        let mut line = Vec::with_capacity(64);
        let mut reader = &input[..];
        let mut read = std::pin::pin!(output_frame::read(&mut reader, &mut line));
        let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
        let mut incoming = None;
        let counted = allocation_counter::measure(|| {
            incoming = Some(read.as_mut().poll(&mut cx));
        });
        let Some(std::task::Poll::Ready(Ok(Incoming::Output(chunk)))) = incoming else {
            panic!("an in-memory frame is read in one poll")
        };
        assert_eq!(chunk.bytes, bytes);
        assert_eq!(counted.count_total, 1);
        assert!(counted.bytes_total <= 8192);
    }
}
