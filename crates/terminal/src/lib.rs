mod contract_handlers;
mod core;
use core::Core;
mod core_tmpdir;
mod draft;
pub use draft::{Draft, Wait};
mod error;
use error::Locked;
pub use error::{Error, FileError};
mod host;
mod identity;
mod input;
mod integration;
mod output;
#[cfg(test)]
mod owner_tests;
mod pictures;
mod program;
mod read_only;
mod reattach;
pub mod reconcile;
mod remote;
mod slots;
mod snapshot;
mod stream;
pub use stream::InputEnded;
mod recorder;
mod scheme;
mod screen;
mod spawn;
pub use spawn::Adopted;
mod status;
pub use status::{BlockedKind, Change, ProgramState, Record};

use screen::{ScreenParser, ScreenState, Seen};

use std::collections::BTreeMap;
use std::io::Write;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::Duration;
use tokio::sync::mpsc::{Sender as InputSender, error::TrySendError};

use async_trait::async_trait;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use contracts::terminal::{
    ExitedEvent, ReadParams, ResizeParams, SchemeParams, SearchParams, Snapshot, SpawnParams,
    TerminalId, TerminalInfo, TitleEvent, WriteParams,
};
use contracts::{Actor, EventData};
use rpc::{Bus, Ctx, Module, OpenError, RpcError};
use serde_json::Value;
use tokio::sync::{broadcast, watch};

use remote::{Link, Remotes};

const EVENT_BACKLOG: usize = 1024;
const OUTPUT_BACKLOG: usize = 256;
const SNAPSHOT_SCROLLBACK: usize = 1000;
const SNAPSHOT_MAX_BYTES: usize = 1_048_576;
const SNAPSHOT_MAX_CELLS: u32 = 65_536;
const SNAPSHOT_MAX_HISTORY_CELLS: usize = 262_144;
const TITLE_ROWS: u16 = 24;
const TITLE_COLS: u16 = 80;
const READ_CHUNK: usize = 8192;
const UNREAD_BYTES: usize = 262_144;
const OWNED_CAP: usize = 8;

pub struct Spawned {
    pub id: String,
    pub events: broadcast::Receiver<Arc<EventData>>,
    pub output: OutputStream,
}

#[derive(Clone, Copy)]
struct Chunk {
    offset: u64,
    len: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Output {
    Bytes { offset: u64, bytes: Arc<[u8]> },
    Gap { from: u64, to: u64 },
}

pub struct OutputStream {
    receiver: broadcast::Receiver<Chunk>,
    log: Arc<Mutex<output::Log>>,
    next: u64,
    after_gap: Option<Chunk>,
}

impl OutputStream {
    pub fn start(&self) -> u64 {
        self.next
    }

    pub async fn next(&mut self) -> Option<Output> {
        tokio::task::yield_now().await;
        let chunk = match self.after_gap.take() {
            Some(chunk) => chunk,
            None => loop {
                match self.receiver.recv().await {
                    Ok(chunk) => break chunk,
                    Err(broadcast::error::RecvError::Lagged(_)) => {}
                    Err(broadcast::error::RecvError::Closed) => return None,
                }
            },
        };
        if chunk.offset > self.next {
            let gap = Output::Gap {
                from: self.next,
                to: chunk.offset,
            };
            self.next = chunk.offset;
            self.after_gap = Some(chunk);
            return Some(gap);
        }
        let end = chunk.offset + u64::from(chunk.len);
        let Ok(log) = self.log.locked("terminal log lock") else {
            return None;
        };
        let start = log.start();
        if start > self.next {
            let gap = Output::Gap {
                from: self.next,
                to: start.min(end),
            };
            self.next = start.min(end);
            self.after_gap = (start < end).then(|| Chunk {
                offset: start,
                len: (end - start) as u32,
            });
            return Some(gap);
        }
        let bytes = log.slice(chunk.offset, end);
        drop(log);
        self.next = end;
        Some(Output::Bytes {
            offset: chunk.offset,
            bytes,
        })
    }
}

struct Handle {
    link: Arc<Mutex<Link>>,
    core_id: String,
    machine: Option<String>,
    input: InputSender<Input>,
    unread: Arc<tokio::sync::Semaphore>,
    ended: watch::Receiver<bool>,
    recorder: Arc<OnceLock<Mutex<recorder::Recording>>>,
    line: draft::Line,
}

impl Handle {
    fn conn(&self) -> Result<Arc<herdr::Conn>, Error> {
        Ok(Arc::clone(&self.link.locked("terminal link")?.conn))
    }

    fn enqueue(&self, id: &str, mut input: Input) -> Result<(), Error> {
        if let Input::Bytes(bytes, _, permit) = &mut input {
            let cost = bytes.len().min(UNREAD_BYTES) as u32;
            match Arc::clone(&self.unread).try_acquire_many_owned(cost) {
                Ok(acquired) => *permit = Some(acquired),
                Err(_) => {
                    return Err(Error::conflict(format!(
                        "terminal {id} is not reading its input"
                    )));
                }
            }
        } else if self.unread.available_permits() == 0 {
            return Err(Error::conflict(format!(
                "terminal {id} is not reading its input"
            )));
        }
        match self.input.try_send(input) {
            Ok(()) => Ok(()),
            Err(TrySendError::Full(_)) => Err(Error::conflict(format!(
                "terminal {id} is not reading its input"
            ))),
            Err(TrySendError::Closed(_)) => Err(Error::internal(format!(
                "terminal {id} can no longer take input"
            ))),
        }
    }
}

pub type Keys = smallvec::SmallVec<[u8; 32]>;

type InputWriter = dyn Fn(Box<dyn Write + Send>) -> Box<dyn Write + Send> + Send + Sync;

type ExitHold =
    dyn Fn() -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send>> + Send + Sync;

type Effect = Box<dyn FnOnce(&mut dyn Write) -> Result<(), Error> + Send>;

enum Input {
    Bytes(
        Keys,
        Vec<recorder::Sample>,
        Option<tokio::sync::OwnedSemaphorePermit>,
    ),
    Effect(Effect, tokio::sync::oneshot::Sender<Result<(), Error>>),
}

struct Entry {
    info: TerminalInfo,
    pid: Option<u32>,
    events: broadcast::Sender<Arc<EventData>>,
    output: Option<broadcast::Sender<Chunk>>,
    handle: Option<Arc<Handle>>,
    read_only: bool,
    screen: Arc<Mutex<ScreenState>>,
}

struct Shared {
    clock: Arc<dyn Fn() -> f64 + Send + Sync>,
    bus: Bus,
    table: Mutex<slots::Table<Entry>>,
    program_ends: Mutex<Vec<Option<watch::Receiver<bool>>>>,
    stopping: Mutex<fixedbitset::FixedBitSet>,
    clean_env: Vec<String>,
    scheme: Mutex<Option<scheme::Palette>>,
    status: broadcast::Sender<Arc<Change>>,
    answer_status_query: AtomicBool,
    last_size: AtomicU32,
    pictures: std::path::PathBuf,
    drafts: tokio::sync::Notify,
    keys: tokio::sync::Notify,
}

impl Entry {
    fn flags(&self) -> u8 {
        let running = if self.handle.is_some() {
            slots::Slot::RUNNING
        } else {
            0
        };
        let read_only = if self.read_only {
            slots::Slot::READ_ONLY
        } else {
            0
        };
        running | read_only
    }
}

impl Shared {
    fn table(&self) -> Result<MutexGuard<'_, slots::Table<Entry>>, Error> {
        self.table.locked("terminal table lock")
    }

    fn mark_stopping(&self, slot: slots::Slot, stopping: bool) {
        if let Ok(mut set) = self.stopping.locked("terminal stopping lock") {
            let index = slot.index();
            if stopping {
                set.grow_and_insert(index);
            } else if index < set.len() {
                set.set(index, false);
            }
        }
    }

    fn is_stopping(&self, slot: slots::Slot) -> bool {
        self.stopping
            .locked("terminal stopping lock")
            .is_ok_and(|set| set.contains(slot.index()))
    }

    fn publish(&self, number: u64, data: EventData) -> Result<(), Error> {
        self.bus.emit(Actor::daemon(), data.clone());
        if let Some(entry) = self.table()?.get(&number) {
            let _ = entry.events.send(Arc::new(data));
        }
        Ok(())
    }

    fn retitle(&self, number: u64, title: String) -> Result<(), Error> {
        let id = number.to_string();
        if let Some(entry) = self.table()?.get_mut(&number) {
            entry.info.title = Some(title.clone());
        }
        self.publish(number, EventData::TerminalTitle(TitleEvent { id, title }))
    }

    fn finish(&self, number: u64, code: Option<i32>) -> Result<(), Error> {
        let id = number.to_string();
        self.program_exited(number)?;
        if let Some(entry) = self.table()?.get_mut(&number) {
            entry.info.running = false;
            entry.handle = None;
            entry.pid = None;
            entry.info.program_pid = None;
            entry.info.exit_code = code;
            entry.output = None;
        }
        self.publish(number, EventData::TerminalExited(ExitedEvent { id, code }))
    }
}

fn stopped(number: u64, what: &str, result: Result<(), Error>) {
    if let Err(err) = result {
        log::warn!("terminal {number}: {what}: {err}");
    }
}

#[cfg(feature = "test-support")]
pub fn test_core() -> Option<std::path::PathBuf> {
    host::default_core()
}

pub struct Terminals {
    #[cfg(feature = "test-support")]
    test_input: Option<Mutex<Box<dyn Write + Send>>>,
    core: Arc<Core>,
    remotes: Arc<Remotes>,
    shared: Arc<Shared>,
    integration_dir: std::path::PathBuf,
    next: AtomicU64,
    high_water: std::path::PathBuf,
    shares_core: std::sync::atomic::AtomicBool,
    input_writer: Option<Arc<InputWriter>>,
    exit_hold: Option<Arc<ExitHold>>,
}

impl Terminals {
    pub fn launch_own_programs(&self) {
        self.shares_core.store(true, Ordering::Relaxed);
    }

    pub fn open(dir: &Path, bus: Bus) -> Result<Self, OpenError> {
        Self::open_with(dir, bus, &[])
    }

    pub fn open_with(dir: &Path, bus: Bus, clean_env: &[&str]) -> Result<Self, OpenError> {
        Ok(Self {
            #[cfg(feature = "test-support")]
            test_input: None,
            core: Arc::new(Core {
                bin: host::default_core(),
                session: host::SESSION.to_owned(),
                ..Core::default()
            }),
            remotes: Arc::new(Remotes::ssh()),
            shared: Arc::new(Shared {
                bus,
                clock: recorder::clock(),
                table: Mutex::default(),
                program_ends: Mutex::default(),
                stopping: Mutex::default(),
                clean_env: clean_env
                    .iter()
                    .map(|marker| (*marker).to_owned())
                    .collect(),
                scheme: Mutex::new(None),
                status: broadcast::channel(EVENT_BACKLOG).0,
                answer_status_query: AtomicBool::new(false),
                last_size: AtomicU32::new(0),
                pictures: dir.join("pictures"),
                drafts: tokio::sync::Notify::new(),
                keys: tokio::sync::Notify::new(),
            }),
            integration_dir: dir.join("shell-integration"),
            next: AtomicU64::new(spawn::resume_after(&dir.join("terminal-high-water"))),
            high_water: dir.join("terminal-high-water"),
            shares_core: std::sync::atomic::AtomicBool::new(false),
            input_writer: None,
            exit_hold: None,
        })
    }

    pub fn with_input_writer(
        mut self,
        adapt: impl Fn(Box<dyn Write + Send>) -> Box<dyn Write + Send> + Send + Sync + 'static,
    ) -> Self {
        self.input_writer = Some(Arc::new(adapt));
        self
    }

    pub fn with_exit_hold<Fut>(mut self, hold: impl Fn() -> Fut + Send + Sync + 'static) -> Self
    where
        Fut: std::future::Future<Output = ()> + Send + 'static,
    {
        self.exit_hold = Some(Arc::new(move || Box::pin(hold())));
        self
    }

    pub async fn spawn(&self, params: SpawnParams) -> Result<Spawned, RpcError> {
        Ok(self.start(params, None, None).await?)
    }

    pub async fn spawn_labelled(
        &self,
        params: SpawnParams,
        labels: Value,
    ) -> Result<Spawned, RpcError> {
        Ok(self.start(params, None, Some(labels)).await?)
    }

    pub async fn spawn_owned(&self, params: SpawnParams, owner: &str) -> Result<Spawned, RpcError> {
        Ok(self.spawn_owned_in(params, owner, None).await?)
    }

    async fn spawn_owned_in(
        &self,
        params: SpawnParams,
        owner: &str,
        labels: Option<Value>,
    ) -> Result<Spawned, Error> {
        let forgot = self.evict_for_cap(owner)?;
        let spawned = self.start(params, Some(owner.to_owned()), labels).await;
        if forgot || spawned.is_ok() {
            self.shared
                .bus
                .emit(Actor::daemon(), EventData::TerminalChanged);
        }
        spawned
    }

    pub async fn spawn_shell_owned(
        &self,
        cwd: &str,
        shell: &str,
        owner: &str,
        env: BTreeMap<String, String>,
        size: (u16, u16),
    ) -> Result<Spawned, RpcError> {
        Ok(self
            .spawn_shell_owned_in(cwd, shell, owner, env, size, None)
            .await?)
    }

    pub async fn spawn_user_shell(
        &self,
        cwd: &str,
        shell: &str,
        owner: &str,
        project: &str,
        data: &str,
        size: (u16, u16),
    ) -> Result<Spawned, RpcError> {
        let labels = crate::reconcile::owner_labels(project, data, owner);
        Ok(self
            .spawn_shell_owned_in(cwd, shell, owner, BTreeMap::new(), size, Some(labels))
            .await?)
    }

    async fn spawn_shell_owned_in(
        &self,
        cwd: &str,
        shell: &str,
        owner: &str,
        env: BTreeMap<String, String>,
        size: (u16, u16),
        labels: Option<Value>,
    ) -> Result<Spawned, Error> {
        window(size.0, size.1)?;
        let start =
            integration::start(&self.integration_dir, shell, &env).map_err(Error::internal)?;
        let mut command = vec![shell.to_owned()];
        command.extend(start.args);
        self.spawn_owned_in(
            SpawnParams {
                cwd: cwd.to_owned(),
                command: Some(command),
                env: start.env,
                unset: Vec::new(),
                cols: size.0,
                rows: size.1,
                machine: None,
            },
            owner,
            labels,
        )
        .await
    }

    pub async fn close(&self, id: &str) -> Result<(), RpcError> {
        Ok(self.close_in(id).await?)
    }

    async fn close_in(&self, id: &str) -> Result<(), Error> {
        let number = parse_terminal_number(id)?;
        let running = {
            let table = self.shared.table()?;
            let entry = table
                .get(&number)
                .ok_or_else(|| Error::not_found(format!("terminal {id}")))?;
            if entry.info.owner.is_none() {
                return Err(invalid(format!("terminal {id} has no owner to close it")));
            }
            entry.handle.is_some()
        };
        if running {
            match self.kill_in(id).await {
                Ok(()) => {}
                Err(err) if err.is_not_found() => {}
                Err(err) => return Err(err),
            }
        }
        if self.shared.table()?.remove(&number).is_none() {
            return Err(Error::not_found(format!("terminal {id}")));
        }
        self.remove_pictures(number);
        self.shared.changed(number, Vec::new());
        self.shared
            .bus
            .emit(Actor::daemon(), EventData::TerminalChanged);
        Ok(())
    }

    pub async fn close_owned_by(&self, owner: &str) -> Result<(), RpcError> {
        Ok(self.close_owned_by_in(owner).await?)
    }

    async fn close_owned_by_in(&self, owner: &str) -> Result<(), Error> {
        let ids: Vec<u64> = self
            .shared
            .table()?
            .iter()
            .filter(|(_, entry)| entry.info.owner.as_deref() == Some(owner))
            .map(|(number, _)| *number)
            .collect();
        for number in &ids {
            let id = number.to_string();
            match self.kill_in(&id).await {
                Ok(()) => {}
                Err(err) if err.is_not_found() => {}
                Err(err) => return Err(err),
            }
            self.shared.table()?.remove(number);
            self.remove_pictures(*number);
            self.shared.changed(*number, Vec::new());
        }
        if !ids.is_empty() {
            self.shared
                .bus
                .emit(Actor::daemon(), EventData::TerminalChanged);
        }
        Ok(())
    }

    pub async fn resize(&self, id: &str, cols: u16, rows: u16) -> Result<(), RpcError> {
        Ok(self.resize_in(id, cols, rows).await?)
    }

    pub fn remember_size(&self, size: Size) {
        let packed = (u32::from(size.cols) << 16) | u32::from(size.rows);
        self.shared.last_size.store(packed, Ordering::Relaxed);
    }

    pub fn last_size(&self) -> Option<Size> {
        let packed = self.shared.last_size.load(Ordering::Relaxed);
        if packed == 0 {
            return None;
        }
        Some(Size {
            cols: (packed >> 16) as u16,
            rows: packed as u16,
        })
    }

    async fn resize_in(&self, id: &str, cols: u16, rows: u16) -> Result<(), Error> {
        window(cols, rows)?;
        self.refuse_read_only(id)?;
        let handle = self.running(id)?;
        let screen = self.screen(id)?;
        let mut state = screen.locked("terminal screen lock")?;
        handle.link.locked("terminal link")?.tx.resize(cols, rows);
        state.cols = cols;
        state.rows = rows;
        if state.snapshot_available && screen::snapshot_size_supported(cols, rows) {
            let keep = SNAPSHOT_SCROLLBACK.min(SNAPSHOT_MAX_HISTORY_CELLS / usize::from(cols));
            state.scrollback_rows = keep;
            if let ScreenParser::Active(parser) = &mut state.parser {
                parser.resize(rows, cols, keep);
            }
        } else {
            state.snapshot_available = false;
        }
        Ok(())
    }

    fn settled_after(state: &ScreenState) -> Result<u64, Error> {
        Ok(state.log.locked("terminal log lock")?.end())
    }

    pub fn read_screen(
        &self,
        id: &str,
        max: Option<u32>,
    ) -> Result<contracts::terminal::Screen, RpcError> {
        Ok(self.read_screen_in(id, max)?)
    }

    fn read_screen_in(
        &self,
        id: &str,
        max: Option<u32>,
    ) -> Result<contracts::terminal::Screen, Error> {
        let cap = output::cap(max)?;
        let screen = self.screen(id)?;
        let mut state = screen.locked("terminal screen lock")?;
        if !state.snapshot_available {
            return Err(Error::conflict(format!(
                "terminal {id} screen is too large to read"
            )));
        }
        let offset = Self::settled_after(&state)?;
        let parser = state
            .ensure_parser()
            .ok_or_else(|| Error::internal("terminal screen parser stopped"))?;
        let (rows, cols) = parser.size();
        let shown = parser.visible_rows();
        Ok(output::screen(cols, rows, offset, shown, cap))
    }

    pub fn read(&self, params: &ReadParams) -> Result<contracts::terminal::Read, RpcError> {
        Ok(self.read_in(params)?)
    }

    fn read_in(&self, params: &ReadParams) -> Result<contracts::terminal::Read, Error> {
        let cap = output::cap(params.max)?;
        let (after, reader) = match (params.after, params.reader.as_deref()) {
            (Some(after), _) => (Some(after), None),
            (None, Some(reader)) => (None, Some(reader)),
            (None, None) => {
                return Err(invalid("terminal.read needs `after` or `reader`"));
            }
        };
        let screen = self.screen(&params.id)?;
        let mut state = screen.locked("terminal screen lock")?;
        let start = after.unwrap_or_else(|| {
            reader
                .and_then(|r| state.cursors.get(r).copied())
                .unwrap_or(0)
        });
        let window = state.log.locked("terminal log lock")?.from(start)?;
        let mut read = output::read(&window, cap);
        if after.is_some_and(|after| after < window.start()) {
            read.truncated_before = Some(window.start());
        }
        if let Some(reader) = reader {
            state.cursors.insert(reader.to_owned(), read.next);
        }
        Ok(read)
    }

    pub fn search(&self, params: &SearchParams) -> Result<contracts::terminal::Search, RpcError> {
        Ok(self.search_in(params)?)
    }

    fn search_in(&self, params: &SearchParams) -> Result<contracts::terminal::Search, Error> {
        let cap = output::cap(params.max)?;
        let window = self.window(&params.id, params.after.unwrap_or(0))?;
        output::search(&window, &params.pattern, cap)
    }

    fn window(&self, id: &str, after: u64) -> Result<output::Window, Error> {
        let screen = self.screen(id)?;
        let log = Arc::clone(&screen.locked("terminal screen lock")?.log);
        log.locked("terminal log lock")?.from(after)
    }

    fn screen(&self, id: &str) -> Result<Arc<Mutex<ScreenState>>, Error> {
        self.screen_at(id, self.slot(id)?)
    }

    fn screen_at(&self, id: &str, slot: slots::Slot) -> Result<Arc<Mutex<ScreenState>>, Error> {
        self.shared
            .table()?
            .at(slot)
            .map(|entry| Arc::clone(&entry.screen))
            .ok_or_else(|| Error::not_found(format!("terminal {id}")))
    }

    pub fn program_pid(&self, id: &str) -> Option<u32> {
        let number = parse_terminal_number(id).ok()?;
        let table = self.shared.table().ok()?;
        table.get(&number).and_then(|entry| entry.pid)
    }

    pub fn owner(&self, id: &str) -> Option<Option<String>> {
        let number = parse_terminal_number(id).ok()?;
        let table = self.shared.table().ok()?;
        table.get(&number).map(|entry| entry.info.owner.clone())
    }

    pub fn last_user_input(&self, id: &str) -> Option<tokio::time::Instant> {
        self.handle(id)?.line.last_key()
    }

    pub fn draft(&self, id: &str) -> Option<Draft> {
        Some(self.handle(id)?.line.draft())
    }

    pub fn submitted(&self, id: &str) {
        if self
            .handle(id)
            .is_some_and(|handle| handle.line.submitted())
        {
            self.shared.drafts.notify_one();
        }
    }

    pub fn clear_draft(&self, id: &str) {
        if self.handle(id).is_some_and(|handle| handle.line.clear()) {
            self.shared.drafts.notify_one();
        }
    }

    pub async fn user_typed(&self) {
        self.shared.keys.notified().await;
    }

    pub async fn draft_moved(&self) {
        self.shared.drafts.notified().await;
    }

    fn handle(&self, id: &str) -> Option<Arc<Handle>> {
        let slot = self.slot(id).ok()?;
        self.running_at(id, slot).ok()
    }

    pub fn claim_free_shell(&self, owner: &str) -> Option<String> {
        let table = self.shared.table().ok()?;
        let mut owned: Vec<_> = table
            .iter()
            .filter(|(_, entry)| entry.info.running && entry.info.owner.as_deref() == Some(owner))
            .collect();
        owned.sort_by_key(|(number, _)| **number);
        owned.into_iter().find_map(|(number, entry)| {
            let mut state = entry.screen.locked("terminal screen lock").ok()?;
            state.status.claim_prompt().then(|| number.to_string())
        })
    }

    fn slot(&self, id: &str) -> Result<slots::Slot, Error> {
        let number = parse_terminal_number(id)?;
        let table = self.shared.table()?;
        table
            .slot(number)
            .and_then(|slot| Some(slot.with(table.at(slot)?.flags())))
            .ok_or_else(|| Error::not_found(format!("terminal {id}")))
    }

    fn running(&self, id: &str) -> Result<Arc<Handle>, Error> {
        self.running_at(id, self.slot(id)?)
    }

    fn running_at(&self, id: &str, slot: slots::Slot) -> Result<Arc<Handle>, Error> {
        if !slot.has(slots::Slot::RUNNING) {
            return Err(Error::not_found(format!("running terminal {id}")));
        }
        self.shared
            .table()?
            .at(slot)
            .and_then(|entry| entry.handle.clone())
            .ok_or_else(|| Error::not_found(format!("running terminal {id}")))
    }

    pub fn subscribe(&self, id: &str) -> Result<broadcast::Receiver<Arc<EventData>>, RpcError> {
        Ok(self.subscribe_in(id)?)
    }

    fn subscribe_in(&self, id: &str) -> Result<broadcast::Receiver<Arc<EventData>>, Error> {
        let number = parse_terminal_number(id)?;
        let table = self.shared.table()?;
        table
            .get(&number)
            .filter(|entry| entry.handle.is_some() || entry.read_only)
            .map(|entry| entry.events.subscribe())
            .ok_or_else(|| Error::not_found(format!("terminal {id}")))
    }

    pub fn subscribe_output(&self, id: &str) -> Result<OutputStream, RpcError> {
        Ok(self.subscribe_output_in(id)?)
    }

    fn subscribe_output_in(&self, id: &str) -> Result<OutputStream, Error> {
        let number = parse_terminal_number(id)?;
        let (start, receiver, log) = {
            let table = self.shared.table()?;
            let entry = table
                .get(&number)
                .filter(|entry| entry.handle.is_some() || entry.read_only)
                .ok_or_else(|| Error::not_found(format!("terminal {id}")))?;
            let sender = entry
                .output
                .as_ref()
                .ok_or_else(|| Error::not_found(format!("terminal {id}")))?;
            let log = Arc::clone(&entry.screen.locked("terminal screen lock")?.log);
            let end = log.locked("terminal log lock")?.end();
            (end, sender.subscribe(), log)
        };
        Ok(OutputStream {
            receiver,
            log,
            next: start,
            after_gap: None,
        })
    }

    pub fn set_program_status(&self, id: &str, status: Option<contracts::Status>) {
        let Ok(number) = id.parse() else { return };
        match self.shared.table() {
            Ok(mut table) => {
                if let Some(entry) = table.get_mut(&number) {
                    entry.info.status = status;
                }
            }
            Err(err) => log::warn!("terminal {number}: program status dropped: {err}"),
        }
    }

    pub fn answer_status_query(&self, on: bool) {
        self.shared.answer_status_query.store(on, Ordering::Relaxed);
    }

    pub async fn set_scheme(&self, params: SchemeParams) -> Result<(), RpcError> {
        Ok(self.set_scheme_in(params).await?)
    }

    async fn set_scheme_in(&self, params: SchemeParams) -> Result<(), Error> {
        let palette = scheme::Palette::parse(&params)?;
        let before = self
            .shared
            .scheme
            .locked("terminal scheme lock")?
            .replace(palette);
        if before.is_some_and(|before| before.scheme == palette.scheme) {
            return Ok(());
        }
        let running: Vec<_> = {
            let table = self.shared.table()?;
            table
                .iter()
                .filter_map(|(number, entry)| {
                    let handle = entry.handle.clone()?;
                    let slot = table.slot(*number)?.with(entry.flags());
                    Some((*number, slot, Arc::clone(&entry.screen), handle))
                })
                .collect()
        };
        for (number, slot, screen, handle) in running {
            handle
                .link
                .locked("terminal link")?
                .tx
                .facts(&palette.display());
            if screen.locked("terminal screen lock")?.scheme_notices {
                let mut notice = Keys::new();
                palette.notice(&mut notice);
                self.shared.type_into(slot, number, &notice);
            }
        }
        Ok(())
    }

    pub async fn exec(
        &self,
        machine: &str,
        argv: &[String],
        cwd: &str,
        limit: Duration,
    ) -> Result<herdr::Exec, RpcError> {
        let conn = self.remote(machine).await?;
        conn.exec(argv, cwd, limit)
            .await
            .map_err(|err| Error::core(&err).into())
    }

    pub async fn file_read(&self, machine: &str, path: &str) -> Result<String, FileError> {
        let conn = self.remote(machine).await.map_err(FileError::from)?;
        conn.file_read(path, None).await.map_err(FileError::core)
    }

    pub async fn file_write(
        &self,
        machine: &str,
        path: &str,
        bytes: &[u8],
    ) -> Result<(), FileError> {
        let conn = self.remote(machine).await.map_err(FileError::from)?;
        conn.file_write(path, None, bytes)
            .await
            .map(drop)
            .map_err(FileError::core)
    }

    pub async fn machine_names(&self) -> Result<Vec<String>, RpcError> {
        Ok(self
            .machine_hosts()
            .await?
            .into_iter()
            .map(|(name, _)| name)
            .collect())
    }

    async fn machine_hosts(&self) -> Result<Vec<(String, String)>, Error> {
        let core = self.core().await?;
        let machines = core.machine_list().await.map_err(|err| Error::core(&err))?;
        Ok(machines
            .into_iter()
            .map(|m| {
                let host = m.dial_host();
                (m.name, host)
            })
            .collect())
    }

    async fn dial_host(&self, machine: &str) -> String {
        let Ok(hosts) = self.machine_hosts().await else {
            return machine.to_owned();
        };
        hosts
            .into_iter()
            .find(|(name, _)| name == machine)
            .map_or_else(|| machine.to_owned(), |(_, host)| host)
    }

    async fn remote(&self, machine: &str) -> Result<Arc<herdr::Conn>, Error> {
        Ok(self.remote_with_host(machine).await?.0)
    }

    async fn remote_with_host(&self, machine: &str) -> Result<(Arc<herdr::Conn>, String), Error> {
        let host = self.dial_host(machine).await;
        let conn = self.remotes.conn(machine, &host).await?;
        Ok((conn, host))
    }

    pub async fn list(&self) -> Vec<TerminalInfo> {
        let mut infos = Vec::new();
        match self.shared.table() {
            Ok(table) => infos.extend(table.values().map(|entry| entry.info.clone())),
            Err(err) => log::warn!("terminals not listed: {err}"),
        }
        infos.sort_by_key(|info| info.id.parse::<u64>().unwrap_or(u64::MAX));
        infos
    }
}

fn within(bytes: &[u8], range: impl std::slice::SliceIndex<[u8], Output = [u8]>) -> &[u8] {
    bytes.get(range).unwrap_or_default()
}

fn parse_terminal_number(id: &str) -> Result<u64, Error> {
    #[cfg(test)]
    slots::tests::PARSES.with(|parses| parses.set(parses.get() + 1));
    let canonical =
        id.bytes().all(|byte| byte.is_ascii_digit()) && (id == "0" || !id.starts_with('0'));
    id.parse::<u64>()
        .ok()
        .filter(|_| canonical)
        .ok_or_else(|| invalid(format!("not a terminal id: {id:?}")))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Size {
    pub cols: u16,
    pub rows: u16,
}

pub fn window(cols: u16, rows: u16) -> Result<Size, RpcError> {
    if cols == 0 || rows == 0 {
        return Err(invalid("cols and rows must be at least 1").into());
    }
    Ok(Size { cols, rows })
}

fn invalid(message: impl Into<String>) -> Error {
    Error::InvalidParams(message.into())
}

#[async_trait]
impl Module for Terminals {
    fn namespaces(&self) -> &'static [&'static str] {
        &["terminal"]
    }

    async fn call(&self, ctx: &Ctx, method: &str, value: Value) -> Result<Value, RpcError> {
        contracts::terminal_methods!(rpc::dispatch_methods, Terminals, self, ctx, method, value)
    }
}

pub fn prefer_current_thread() {
    #[cfg(target_os = "macos")]
    if let Err(err) = qos_threads::set_current_thread(qos_threads::Qos::High) {
        log::warn!("thread QoS unchanged: {err}");
    }
}
