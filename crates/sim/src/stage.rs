//! Runs the world's own players as futures on the world's clock.

use futures::StreamExt as _;
use futures::channel::{mpsc, oneshot};
use futures::executor::{LocalPool, LocalSpawner};
use futures::future::{Either, select};
use futures::task::LocalSpawnExt;
use rand::rngs::StdRng;
use rand::{RngExt, SeedableRng};
use sim::{Event, World};
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::fs::File;
use std::future::Future;
use std::io::{ErrorKind, Read, Write};
use std::ops::Range;
use std::os::fd::{AsRawFd, OwnedFd, RawFd};
use std::pin::pin;
use std::process::Command;
use std::rc::Rc;
use std::time::Duration;

/// Acts on a descriptor that is ready; `false` when it has ended.
type Source = Box<dyn FnMut() -> bool>;

pub struct Stage {
    pub world: RefCell<World>,
    spawner: LocalSpawner,
    timers: RefCell<BTreeMap<(Duration, u64), oneshot::Sender<()>>>,
    turns: Cell<u64>,
    sources: RefCell<BTreeMap<RawFd, Source>>,
    exits: RefCell<BTreeMap<i32, oneshot::Sender<i32>>>,
    random: RefCell<StdRng>,
    blows: RefCell<Option<mpsc::UnboundedSender<Blow>>>,
}

/// What a fault leaves for the players of the world to act on.
pub enum Blow {
    /// The Daemon stands at the effect with this number, and goes on once the players have acted.
    Parked(u64),
    /// The machine lost its power, and every process with it.
    Dark,
}

pub type Bytes = mpsc::UnboundedSender<Vec<u8>>;

/// The story did not end within the time given.
#[derive(Debug)]
pub struct Late;

pub fn unblock(fd: RawFd) {
    unsafe {
        let flags = libc::fcntl(fd, libc::F_GETFL);
        libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK);
    }
}

impl Stage {
    pub fn new(world: World, pool: &LocalPool, seed: u64) -> Rc<Self> {
        Rc::new(Self {
            world: RefCell::new(world),
            spawner: pool.spawner(),
            timers: RefCell::default(),
            turns: Cell::new(0),
            sources: RefCell::default(),
            exits: RefCell::default(),
            random: RefCell::new(StdRng::seed_from_u64(seed)),
            blows: RefCell::default(),
        })
    }

    pub fn now(&self) -> Duration {
        self.world.borrow().clock().now()
    }

    pub fn between(&self, range: Range<u64>) -> u64 {
        self.random.borrow_mut().random_range(range)
    }

    pub fn chance(&self, percent: u64) -> bool {
        self.between(0..100) < percent
    }

    pub fn uuid(&self) -> String {
        let bits: u128 = self.random.borrow_mut().random();
        let hex = format!("{bits:032x}");
        format!(
            "{}-{}-4{}-8{}-{}",
            &hex[..8],
            &hex[8..12],
            &hex[13..16],
            &hex[17..20],
            &hex[20..]
        )
    }

    pub fn play(&self, part: impl Future<Output = ()> + 'static) {
        self.spawner
            .spawn_local(part)
            .expect("the pool lives as long as the stage");
    }

    pub fn sleep(&self, time: Duration) -> impl Future<Output = ()> + 'static {
        let (wake, woken) = oneshot::channel();
        let turn = self.turns.replace(self.turns.get() + 1);
        self.timers
            .borrow_mut()
            .insert((self.now() + time, turn), wake);
        async move { woken.await.unwrap_or(()) }
    }

    /// Some time out of `range`, in milliseconds.
    pub fn pause(&self, range: Range<u64>) -> impl Future<Output = ()> + 'static {
        self.sleep(Duration::from_millis(self.between(range)))
    }

    /// What the future gives, or nothing when the time is over first.
    pub async fn within<T>(&self, time: Duration, work: impl Future<Output = T>) -> Option<T> {
        match select(pin!(work), pin!(self.sleep(time))).await {
            Either::Left((value, _)) => Some(value),
            Either::Right(_) => None,
        }
    }

    /// Calls `act` each time that `fd` is ready, until it returns `false`.
    pub fn watch(&self, fd: RawFd, act: impl FnMut() -> bool + 'static) {
        self.world.borrow().watch(fd).expect("watch a descriptor");
        self.sources.borrow_mut().insert(fd, Box::new(act));
    }

    /// Ends what [`Self::watch`] began on `fd`, and drops its `act` with all that it holds.
    pub fn unwatch(&self, fd: RawFd) {
        let act = self.sources.borrow_mut().remove(&fd);
        if act.is_some() {
            self.world
                .borrow()
                .unwatch(fd)
                .expect("stop watching a descriptor");
        }
    }

    /// The bytes that arrive on `fd`; the channel closes at its end.
    pub fn read(&self, fd: impl Into<OwnedFd>) -> mpsc::UnboundedReceiver<Vec<u8>> {
        let (tell, heard) = mpsc::unbounded();
        let mut file = File::from(fd.into());
        let raw = file.as_raw_fd();
        unblock(raw);
        self.watch(raw, move || {
            let mut buffer = vec![0; 64 * 1024];
            match file.read(&mut buffer) {
                Ok(0) => false,
                Ok(count) => {
                    buffer.truncate(count);
                    tell.unbounded_send(buffer).is_ok()
                }
                Err(error) => {
                    matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::Interrupted)
                }
            }
        });
        heard
    }

    /// Writes to `fd` in the order given, and closes it when the sender is dropped. What a dead reader misses is lost.
    pub fn write(self: &Rc<Self>, fd: impl Into<OwnedFd>) -> Bytes {
        let (tell, mut told) = mpsc::unbounded::<Vec<u8>>();
        let mut file = File::from(fd.into());
        unblock(file.as_raw_fd());
        let stage = Rc::clone(self);
        self.play(async move {
            while let Some(bytes) = told.next().await {
                let mut rest = &bytes[..];
                while !rest.is_empty() {
                    match file.write(rest) {
                        Ok(count) => rest = &rest[count..],
                        Err(error) if error.kind() == ErrorKind::Interrupted => {}
                        // The programs take what is written before the world goes on; only one that hangs leaves it full.
                        Err(error) if error.kind() == ErrorKind::WouldBlock => {
                            stage.sleep(Duration::from_millis(1)).await;
                        }
                        Err(_) => return,
                    }
                }
            }
        });
        tell
    }

    /// The lines that arrive on `fd`.
    pub fn lines(self: &Rc<Self>, fd: impl Into<OwnedFd>) -> Lines {
        Lines {
            heard: self.read(fd),
            rest: Vec::new(),
        }
    }

    /// Starts a program; the channel tells its `waitpid` status when it ends.
    pub fn start(
        &self,
        command: &mut Command,
    ) -> std::io::Result<(sim::Process, oneshot::Receiver<i32>)> {
        let process = self.world.borrow_mut().start(command)?;
        let (tell, ended) = oneshot::channel();
        self.exits.borrow_mut().insert(process.pid, tell);
        Ok((process, ended))
    }

    /// The faults that ask the players to act, for the one player that listens.
    pub fn blows(&self) -> mpsc::UnboundedReceiver<Blow> {
        let (tell, told) = mpsc::unbounded();
        *self.blows.borrow_mut() = Some(tell);
        told
    }

    fn strike(&self, blow: Blow) {
        if let Some(tell) = &*self.blows.borrow() {
            drop(tell.unbounded_send(blow));
        }
    }

    /// Lets the world run until the story ends, or until `limit`.
    pub fn run<T: 'static>(
        self: &Rc<Self>,
        pool: &mut LocalPool,
        limit: Duration,
        story: impl Future<Output = T> + 'static,
    ) -> Result<T, Late> {
        let (tell, mut told) = oneshot::channel();
        self.play(async move { drop(tell.send(story.await)) });
        loop {
            pool.run_until_stalled();
            if let Ok(Some(end)) = told.try_recv() {
                return Ok(end);
            }
            let next = self
                .timers
                .borrow()
                .keys()
                .next()
                .map_or(limit, |(at, _)| limit.min(*at));
            let event = self.world.borrow_mut().run_until(Some(next));
            match event {
                Event::Ready(fds) => fds.into_iter().for_each(|fd| self.ready(fd)),
                Event::Exit { pid, status } => {
                    if let Some(tell) = self.exits.borrow_mut().remove(&pid) {
                        let _ = tell.send(status);
                    }
                }
                Event::Time if self.now() >= limit => return Err(Late),
                Event::Time => {
                    let now = self.now();
                    let mut timers = self.timers.borrow_mut();
                    while let Some(timer) =
                        timers.first_entry().filter(|timer| timer.key().0 <= now)
                    {
                        let _ = timer.remove().send(());
                    }
                }
                Event::PowerLoss => {
                    for tell in std::mem::take(&mut *self.exits.borrow_mut()).into_values() {
                        let _ = tell.send(libc::SIGKILL);
                    }
                    self.strike(Blow::Dark);
                }
                Event::Parked { effect, .. } => {
                    self.strike(Blow::Parked(effect));
                    pool.run_until_stalled();
                    self.world.borrow_mut().resume();
                }
                Event::Stuck => unreachable!("a deadline was given"),
            }
        }
    }

    fn ready(&self, fd: RawFd) {
        let Some(mut act) = self.sources.borrow_mut().remove(&fd) else {
            return;
        };
        if act() {
            self.sources.borrow_mut().insert(fd, act);
        } else {
            self.sources.borrow_mut().insert(fd, act);
            self.unwatch(fd);
        }
    }
}

pub struct Lines {
    heard: mpsc::UnboundedReceiver<Vec<u8>>,
    rest: Vec<u8>,
}

impl Lines {
    /// The next whole line without its end; nothing once the stream has ended.
    pub async fn next(&mut self) -> Option<Vec<u8>> {
        loop {
            if let Some(end) = self.rest.iter().position(|byte| *byte == b'\n') {
                let mut line: Vec<u8> = self.rest.drain(..=end).collect();
                line.pop();
                return Some(line);
            }
            self.rest.extend(self.heard.next().await?);
        }
    }

    /// Exactly `count` bytes.
    pub async fn exactly(&mut self, count: usize) -> Option<Vec<u8>> {
        while self.rest.len() < count {
            self.rest.extend(self.heard.next().await?);
        }
        Some(self.rest.drain(..count).collect())
    }

    /// All that is still to come.
    pub async fn all(mut self) -> Vec<u8> {
        while let Some(more) = self.heard.next().await {
            self.rest.extend(more);
        }
        self.rest
    }
}
