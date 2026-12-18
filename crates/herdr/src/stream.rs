use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use tokio::sync::mpsc;

use crate::types::Ev;
use crate::wire::{CLOSE, CREDIT_FRAME, DATA, FACTS, Frame, RESIZE, credit_frame, frame};

/// Live channels by number. The first paint follows an attach reply at once, so frames for a
/// channel nobody has opened yet wait in `orphans`, in order.
#[derive(Default)]
pub(crate) struct Channels {
    /// Each live channel's pump queue; its own task waits on the viewer, never the reader.
    pub(crate) live: HashMap<u32, mpsc::UnboundedSender<Ev>>,
    pub(crate) orphans: HashMap<u32, Vec<Ev>>,
    /// Data bytes kept in `orphans`, bounded by [`MAX_ORPHAN_BYTES`].
    pub(crate) orphan_bytes: usize,
}

/// The most Data bytes kept across channels nobody has claimed; a frame past it is dropped.
pub(crate) const MAX_ORPHAN_BYTES: usize = 4 << 20;

/// Events a channel holds for its reader. Its pump waits when it is full, so a viewer that stops
/// reading holds back the credit for what it has not taken.
pub(crate) const CHANNEL_QUEUE: usize = 64;

/// The most events kept per unclaimed channel: what a new channel's queue holds.
const MAX_ORPHAN_EVENTS: usize = CHANNEL_QUEUE;

impl Channels {
    /// Open `channel` for the viewer behind `tx`: its kept frames go first, in order, and a pump
    /// task of its own waits on the viewer's queue (TF9001).
    pub(crate) fn open(
        &mut self,
        channel: u32,
        tx: mpsc::Sender<Ev>,
        credit: mpsc::UnboundedSender<[u8; CREDIT_FRAME]>,
    ) {
        let (pump, mut queued) = mpsc::unbounded_channel();
        for ev in self.orphans.remove(&channel).unwrap_or_default() {
            if let Ev::Data(d) = &ev {
                self.orphan_bytes -= d.len();
            }
            let _ = pump.send(ev);
        }
        self.live.insert(channel, pump);
        tokio::spawn(async move {
            while let Some(ev) = queued.recv().await {
                if let Err(mpsc::error::SendError(Ev::Data(d))) = tx.send(ev).await {
                    refund(&credit, channel, d.len());
                }
            }
        });
    }

    #[cfg(test)]
    pub(crate) fn unclaimed(&self) -> (usize, usize) {
        (self.orphans.values().map(Vec::len).sum(), self.orphan_bytes)
    }
}

pub(crate) type Streams = Arc<Mutex<Channels>>;

pub(crate) fn streams(channels: &Streams) -> std::sync::MutexGuard<'_, Channels> {
    channels
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Queue `ev` for `channel`'s pump, never waiting on the viewer. Credit for Data nobody
/// will take is returned at once.
pub(crate) fn deliver(
    channels: &Streams,
    channel: u32,
    ev: Ev,
    credit: &mpsc::UnboundedSender<[u8; CREDIT_FRAME]>,
) {
    let mut state = streams(channels);
    match state.live.get(&channel) {
        Some(pump) => {
            let _ = pump.send(ev);
        }
        None => {
            let kept = state.orphans.get(&channel).map_or(0, Vec::len);
            match ev {
                // A CLOSE is kept with the frames, in order: the attach reply may still come (MC27).
                Ev::Data(d)
                    if state.orphan_bytes + d.len() > MAX_ORPHAN_BYTES
                        || kept >= MAX_ORPHAN_EVENTS =>
                {
                    refund(credit, channel, d.len());
                }
                ev => {
                    if let Ev::Data(d) = &ev {
                        state.orphan_bytes += d.len();
                    }
                    state.orphans.entry(channel).or_default().push(ev);
                }
            }
        }
    }
}

fn refund(credit: &mpsc::UnboundedSender<[u8; CREDIT_FRAME]>, channel: u32, len: usize) {
    let _ = credit.send(credit_frame(channel, len as u32));
}

/// One attached terminal channel: its bytes in, and the viewer's input and size out.
pub struct Stream {
    pub(crate) channel: u32,
    pub(crate) rx: mpsc::Receiver<Ev>,
    pub(crate) out: mpsc::UnboundedSender<Frame>,
    pub(crate) credit: mpsc::UnboundedSender<[u8; CREDIT_FRAME]>,
}

/// The sending half of a [`Stream`], for the thread that types while another reads.
#[derive(Clone)]
pub struct Sender {
    channel: u32,
    out: mpsc::UnboundedSender<Frame>,
}

impl Sender {
    /// Type `bytes` through the fast stream.
    pub fn send(&self, bytes: &[u8]) {
        let _ = self.out.send(frame(self.channel, DATA, bytes));
    }

    /// Take the terminal's size (the last active non-observer sets it).
    pub fn resize(&self, cols: u16, rows: u16) {
        let mut p = cols.to_le_bytes().to_vec();
        p.extend_from_slice(&rows.to_le_bytes());
        let _ = self.out.send(frame(self.channel, RESIZE, &p));
    }

    /// Replace this viewer's display facts ([`crate::display`] plus `fg`/`bg`), which herdr-core
    /// answers the program's colour queries from.
    pub fn facts(&self, display: &serde_json::Value) {
        if let Ok(payload) = serde_json::to_vec(display) {
            let _ = self.out.send(frame(self.channel, FACTS, &payload));
        }
    }

    /// Detach; the program keeps running.
    pub fn close(&self) {
        let _ = self.out.send(frame(self.channel, CLOSE, &[]));
    }
}

impl Stream {
    /// The sending half, which outlives borrowing the stream for reads.
    pub fn sender(&self) -> Sender {
        Sender {
            channel: self.channel,
            out: self.out.clone(),
        }
    }

    /// Type `bytes` through the fast stream.
    pub fn send(&self, bytes: &[u8]) {
        self.sender().send(bytes);
    }

    /// Take the terminal's size (the last active non-observer sets it).
    pub fn resize(&self, cols: u16, rows: u16) {
        self.sender().resize(cols, rows);
    }

    /// Detach; the program keeps running.
    pub fn close(&self) {
        self.sender().close();
    }

    /// The next event, or `None` once the channel is closed and drained.
    pub async fn next(&mut self) -> Option<Ev> {
        let ev = self.rx.recv().await;
        self.consumed(ev.as_ref());
        ev
    }

    /// [`Stream::next`] for a thread that is not on the runtime.
    pub fn blocking_next(&mut self) -> Option<Ev> {
        let ev = self.rx.blocking_recv();
        self.consumed(ev.as_ref());
        ev
    }

    /// TF8931c: the credit for a Data frame returns once the viewer has taken it.
    fn consumed(&self, ev: Option<&Ev>) {
        if let Some(Ev::Data(d)) = ev {
            refund(&self.credit, self.channel, d.len());
        }
    }
}
