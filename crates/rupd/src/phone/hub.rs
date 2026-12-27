use std::collections::HashMap;
use std::sync::{Arc, Weak};

use parking_lot::Mutex;
use tokio::sync::mpsc;

const PENDING: usize = 64;

pub(crate) type Out = Arc<dyn Fn(u64, &[u8]) + Send + Sync>;

pub(crate) trait Encode: Send + Sync {
    fn list(&self, change: &serde_json::Value) -> Vec<u8>;
    fn output(&self, terminal: &str, bytes: &[u8]) -> Vec<u8>;
    fn moved(&self) -> Vec<u8> {
        b"event: moved\ndata: {}\n\n".to_vec()
    }
    fn ended(&self, message: &str) -> Vec<u8> {
        format!(
            "event: ended\ndata: {}\n\n",
            serde_json::json!({"message": message})
        )
        .into_bytes()
    }
}

pub(crate) trait Source: Send + Sync {
    fn open(&self, terminal: &str, out: Out) -> Option<Box<dyn Send>>;
}

enum Gate {
    Waiting(Vec<(u64, Arc<[u8]>)>),
    Live,
}

struct Watched {
    _subscription: Box<dyn Send>,
    phones: HashMap<u32, Gate>,
}

#[derive(Default)]
struct Phones {
    #[cfg(test)]
    next: u32,
    connected: HashMap<u32, mpsc::Sender<Arc<[u8]>>>,
    watched: HashMap<String, Watched>,
}

pub(crate) struct Hub {
    encoder: Arc<dyn Encode>,
    source: Arc<dyn Source>,
    me: Weak<Hub>,
    state: Mutex<Phones>,
}

pub(crate) struct Link {
    hub: Arc<Hub>,
    id: u32,
    sender: mpsc::Sender<Arc<[u8]>>,
    pub(crate) frames: mpsc::Receiver<Arc<[u8]>>,
}

impl Link {
    pub(crate) fn leave(self) -> bool {
        self.release()
    }

    fn release(&self) -> bool {
        let mut state = self.hub.state.lock();
        if !state
            .connected
            .get(&self.id)
            .is_some_and(|tx| tx.same_channel(&self.sender))
        {
            return false;
        }
        state.connected.remove(&self.id);
        state.watched.retain(|_, watched| {
            watched.phones.remove(&self.id);
            !watched.phones.is_empty()
        });
        true
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        self.release();
    }
}

#[cfg(test)]
impl Link {
    pub(crate) fn open(&self, terminal: &str) {
        self.hub.open(self.id, terminal);
        self.hub.draw(self.id, terminal, None);
    }

    pub(crate) fn close(&self, terminal: &str) {
        self.hub.close(self.id, terminal);
    }
}

impl Hub {
    pub(crate) fn new(encoder: Arc<dyn Encode>, source: Arc<dyn Source>) -> Arc<Self> {
        Arc::new_cyclic(|me| Self {
            encoder,
            source,
            me: me.clone(),
            state: Mutex::default(),
        })
    }

    pub(crate) fn connect_as(self: &Arc<Self>, id: u32) -> Link {
        let (tx, frames) = mpsc::channel(PENDING);
        let mut state = self.state.lock();
        state.connected.insert(id, tx.clone());
        state.watched.retain(|_, watched| {
            watched.phones.remove(&id);
            !watched.phones.is_empty()
        });
        Link {
            hub: Arc::clone(self),
            id,
            sender: tx,
            frames,
        }
    }

    pub(crate) fn is_connected(&self, id: u32) -> bool {
        self.state.lock().connected.contains_key(&id)
    }

    #[cfg(test)]
    pub(crate) fn connect(self: &Arc<Self>) -> Link {
        let id = {
            let mut state = self.state.lock();
            state.next += 1;
            state.next
        };
        self.connect_as(id)
    }

    pub(crate) fn open(&self, phone: u32, terminal: &str) -> bool {
        let mut state = self.state.lock();
        if !state.connected.contains_key(&phone) {
            return false;
        }
        if let Some(watched) = state.watched.get_mut(terminal) {
            watched.phones.insert(phone, Gate::Waiting(Vec::new()));
            return true;
        }
        let hub = self.me.clone();
        let name = terminal.to_owned();
        let out: Out = Arc::new(move |offset, bytes| {
            if let Some(hub) = hub.upgrade() {
                hub.output(&name, offset, bytes);
            }
        });
        let Some(subscription) = self.source.open(terminal, out) else {
            return false;
        };
        state.watched.insert(
            terminal.to_owned(),
            Watched {
                _subscription: subscription,
                phones: HashMap::from([(phone, Gate::Waiting(Vec::new()))]),
            },
        );
        true
    }

    pub(crate) fn close(&self, phone: u32, terminal: &str) {
        let mut state = self.state.lock();
        if let Some(watched) = state.watched.get_mut(terminal) {
            watched.phones.remove(&phone);
            if watched.phones.is_empty() {
                state.watched.remove(terminal);
            }
        }
    }

    pub(crate) fn tell_ended(&self, phone: u32, message: &str) {
        self.tell(phone, self.encoder.ended(message));
    }

    pub(crate) fn tell_moved(&self, phone: u32) {
        self.tell(phone, self.encoder.moved());
    }

    fn tell(&self, phone: u32, frame: Vec<u8>) {
        let state = self.state.lock();
        if let Some(tx) = state.connected.get(&phone) {
            let _ = tx.try_send(frame.into());
        }
    }

    pub(crate) fn has_phones(&self) -> bool {
        !self.state.lock().connected.is_empty()
    }

    pub(crate) fn list_changed(&self, change: &serde_json::Value) {
        if self.state.lock().connected.is_empty() {
            return;
        }
        let frame: Arc<[u8]> = self.encoder.list(change).into();
        for tx in self.state.lock().connected.values() {
            let _ = tx.try_send(Arc::clone(&frame));
        }
    }

    pub(crate) fn draw(&self, phone: u32, terminal: &str, screen: Option<(u64, &[u8])>) {
        let mut state = self.state.lock();
        let state = &mut *state;
        let Some(gate) = state
            .watched
            .get_mut(terminal)
            .and_then(|watched| watched.phones.get_mut(&phone))
        else {
            return;
        };
        let Gate::Waiting(waiting) = std::mem::replace(gate, Gate::Live) else {
            return;
        };
        let Some(tx) = state.connected.get(&phone) else {
            return;
        };
        let floor = screen.map_or(0, |(after, _)| after);
        let frames = screen
            .map(|(_, bytes)| bytes)
            .filter(|bytes| !bytes.is_empty())
            .into_iter()
            .chain(waiting.iter().filter_map(|(offset, bytes)| {
                let skip = usize::try_from(floor.saturating_sub(*offset)).unwrap_or(usize::MAX);
                bytes.get(skip..).filter(|rest| !rest.is_empty())
            }));
        for bytes in frames {
            let _ = tx.try_send(self.encoder.output(terminal, bytes).into());
        }
    }

    fn output(&self, terminal: &str, offset: u64, bytes: &[u8]) {
        let mut state = self.state.lock();
        let state = &mut *state;
        let Some(watched) = state.watched.get_mut(terminal) else {
            return;
        };
        let mut frame: Option<Arc<[u8]>> = None;
        for (id, gate) in &mut watched.phones {
            match gate {
                Gate::Waiting(waiting) => waiting.push((offset, bytes.into())),
                Gate::Live => {
                    let frame =
                        frame.get_or_insert_with(|| self.encoder.output(terminal, bytes).into());
                    if let Some(tx) = state.connected.get(id) {
                        let _ = tx.try_send(Arc::clone(frame));
                    }
                }
            }
        }
    }
}
