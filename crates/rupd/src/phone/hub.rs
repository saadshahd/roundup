use std::collections::HashMap;
use std::sync::{Arc, Weak};

use async_trait::async_trait;
use parking_lot::Mutex;
use tokio::sync::mpsc;

use super::Aborting;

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

#[async_trait]
pub(crate) trait View: Send {
    async fn next(&mut self) -> Option<Arc<[u8]>>;
}

pub(crate) trait Source: Send + Sync {
    fn open(&self, terminal: &str, out: Out) -> Option<Box<dyn Send>>;
    fn has_views(&self) -> bool {
        false
    }
}

enum Gate {
    Waiting(Vec<(u64, Arc<[u8]>)>),
    Live,
}

struct Watched {
    _subscription: Box<dyn Send>,
    phones: HashMap<u32, Gate>,
}

struct Line {
    told: mpsc::Sender<Arc<[u8]>>,
    drawn: mpsc::Sender<Arc<[u8]>>,
}

#[derive(Default)]
struct Phones {
    #[cfg(test)]
    next: u32,
    connected: HashMap<u32, Line>,
    watched: HashMap<String, Watched>,
    views: HashMap<u32, Aborting>,
}

impl Phones {
    fn forget(&mut self, phone: u32) {
        self.views.remove(&phone);
        self.watched.retain(|_, watched| {
            watched.phones.remove(&phone);
            !watched.phones.is_empty()
        });
    }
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
    drawn: mpsc::Receiver<Arc<[u8]>>,
}

impl Link {
    pub(crate) async fn next(&mut self) -> Option<Arc<[u8]>> {
        tokio::select! {
            Some(frame) = self.drawn.recv() => Some(frame),
            frame = self.frames.recv() => frame,
        }
    }

    pub(crate) fn leave(self) -> bool {
        self.release()
    }

    fn release(&self) -> bool {
        let mut state = self.hub.state.lock();
        if !state
            .connected
            .get(&self.id)
            .is_some_and(|line| line.told.same_channel(&self.sender))
        {
            return false;
        }
        state.connected.remove(&self.id);
        state.forget(self.id);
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
        let (to_draw, drawn) = mpsc::channel(1);
        let mut state = self.state.lock();
        state.connected.insert(
            id,
            Line {
                told: tx.clone(),
                drawn: to_draw,
            },
        );
        state.forget(id);
        Link {
            hub: Arc::clone(self),
            id,
            sender: tx,
            frames,
            drawn,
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

    pub(crate) fn has_views(&self) -> bool {
        self.source.has_views()
    }

    pub(crate) fn show(&self, phone: u32, terminal: &str, mut view: Box<dyn View>) {
        let mut state = self.state.lock();
        let Some(drawn) = state.connected.get(&phone).map(|line| line.drawn.clone()) else {
            return;
        };
        let (encoder, terminal) = (Arc::clone(&self.encoder), terminal.to_owned());
        let pump = Aborting(tokio::spawn(async move {
            while let Ok(room) = drawn.reserve().await {
                let Some(frame) = view.next().await else {
                    return;
                };
                room.send(encoder.output(&terminal, &frame).into());
            }
        }));
        state.views.insert(phone, pump);
    }

    pub(crate) fn close(&self, phone: u32, terminal: &str) {
        let mut state = self.state.lock();
        state.views.remove(&phone);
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
        if let Some(line) = state.connected.get(&phone) {
            let _ = line.told.try_send(frame.into());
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
        for line in self.state.lock().connected.values() {
            let _ = line.told.try_send(Arc::clone(&frame));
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
        let Some(line) = state.connected.get(&phone) else {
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
            let _ = line
                .told
                .try_send(self.encoder.output(terminal, bytes).into());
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
                    if let Some(line) = state.connected.get(id) {
                        let _ = line.told.try_send(Arc::clone(frame));
                    }
                }
            }
        }
    }
}
