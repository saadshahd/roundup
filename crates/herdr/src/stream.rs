#![allow(clippy::disallowed_methods)]
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use tokio::sync::mpsc;

use crate::types::Ev;
use crate::wire::{CLOSE, CREDIT_FRAME, DATA, FACTS, Frame, RESIZE, credit_frame, frame};

#[derive(Default)]
pub(crate) struct Channels {
    pub(crate) live: HashMap<u32, mpsc::UnboundedSender<Ev>>,
    pub(crate) orphans: HashMap<u32, Vec<Ev>>,
    pub(crate) orphan_bytes: usize,
}

pub(crate) const MAX_ORPHAN_BYTES: usize = 4 << 20;

pub(crate) const CHANNEL_QUEUE: usize = 64;

const MAX_ORPHAN_EVENTS: usize = CHANNEL_QUEUE;

impl Channels {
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

pub struct Stream {
    pub(crate) channel: u32,
    pub(crate) rx: mpsc::Receiver<Ev>,
    pub(crate) out: mpsc::UnboundedSender<Frame>,
    pub(crate) credit: mpsc::UnboundedSender<[u8; CREDIT_FRAME]>,
}

#[derive(Clone)]
pub struct Sender {
    channel: u32,
    out: mpsc::UnboundedSender<Frame>,
}

impl Sender {
    pub fn send(&self, bytes: &[u8]) {
        let _ = self.out.send(frame(self.channel, DATA, bytes));
    }

    pub fn resize(&self, cols: u16, rows: u16) {
        let mut p = cols.to_le_bytes().to_vec();
        p.extend_from_slice(&rows.to_le_bytes());
        let _ = self.out.send(frame(self.channel, RESIZE, &p));
    }

    pub fn facts(&self, display: &serde_json::Value) {
        if let Ok(payload) = serde_json::to_vec(display) {
            let _ = self.out.send(frame(self.channel, FACTS, &payload));
        }
    }

    pub fn close(&self) {
        let _ = self.out.send(frame(self.channel, CLOSE, &[]));
    }
}

impl Stream {
    pub fn sender(&self) -> Sender {
        Sender {
            channel: self.channel,
            out: self.out.clone(),
        }
    }

    pub fn send(&self, bytes: &[u8]) {
        self.sender().send(bytes);
    }

    pub fn resize(&self, cols: u16, rows: u16) {
        self.sender().resize(cols, rows);
    }

    pub fn close(&self) {
        self.sender().close();
    }

    pub async fn next(&mut self) -> Option<Ev> {
        let ev = self.rx.recv().await;
        self.consumed(ev.as_ref());
        ev
    }

    fn consumed(&self, ev: Option<&Ev>) {
        if let Some(Ev::Data(d)) = ev {
            refund(&self.credit, self.channel, d.len());
        }
    }
}
