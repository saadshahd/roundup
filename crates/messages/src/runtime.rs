use super::*;
use provenance::now_ms;
use std::collections::HashMap;

#[derive(Clone, Default)]
pub(crate) struct IdSet(fixedbitset::FixedBitSet);

#[derive(Default)]
pub(crate) struct IdLabels(Vec<Option<std::borrow::Cow<'static, str>>>);

impl IdLabels {
    pub(crate) fn get(&self, id: &u32) -> Option<&str> {
        self.0.get(*id as usize)?.as_deref()
    }

    pub(crate) fn insert(&mut self, id: u32, label: impl Into<std::borrow::Cow<'static, str>>) {
        let at = id as usize;
        if self.0.len() <= at {
            self.0.resize(at + 1, None);
        }
        if let Some(cell) = self.0.get_mut(at) {
            *cell = Some(label.into());
        }
    }

    pub(crate) fn remove(&mut self, id: &u32) {
        if let Some(cell) = self.0.get_mut(*id as usize) {
            *cell = None;
        }
    }

    pub(crate) fn retain(&mut self, keep: impl Fn(u32) -> bool) {
        for (at, cell) in self.0.iter_mut().enumerate() {
            if cell.is_some() && !keep(at as u32) {
                *cell = None;
            }
        }
    }

    #[cfg(test)]
    pub(crate) fn is_empty(&self) -> bool {
        self.0.iter().all(Option::is_none)
    }
}

impl IdSet {
    pub(crate) fn contains(&self, id: &u32) -> bool {
        self.0.contains(*id as usize)
    }

    pub(crate) fn insert(&mut self, id: u32) {
        self.0.grow_and_insert(id as usize);
    }

    pub(crate) fn remove(&mut self, id: &u32) -> bool {
        let at = *id as usize;
        at < self.0.len() && {
            let had = self.0.contains(at);
            self.0.set(at, false);
            had
        }
    }

    pub(crate) fn extend(&mut self, ids: impl IntoIterator<Item = u32>) {
        for id in ids {
            self.insert(id);
        }
    }
}

impl Env {
    pub fn system(touches: Arc<provenance::Touches>) -> Self {
        Self {
            touches,
            clock: Arc::new(|| now_ms().max(0)),
            fault: Arc::new(|_| Ok(())),
        }
    }
}

pub(super) struct Inner {
    pub(super) store: Mutex<Store>,
    pub(super) agents: Arc<dyn Module>,
    pub(super) bus: Bus,
    pub(super) listener_started: std::sync::Once,
    pub(super) events: Mutex<Option<rpc::Live>>,
    pub(super) touches: Arc<provenance::Touches>,
    pub(super) clock: Clock,
    pub(super) opened: tokio::time::Instant,
    pub(super) handed: Mutex<HashMap<u32, tokio::time::Instant>>,
    pub(super) queued: Mutex<HashMap<String, store::Binding>>,
    pub(super) fault: Fault,
    #[cfg(test)]
    pub(super) completed: tokio::sync::broadcast::Sender<&'static str>,
    pub(super) pushes: tokio::sync::Mutex<pushes::Ledger>,
    pub(super) comparing: tokio::sync::Mutex<()>,
    pub(super) kept_back: Mutex<crate::kept_back::KeptBack>,
    pub(super) work: Arc<tokio::sync::Notify>,
    pub(super) delivery: tokio::sync::RwLock<()>,
    pub(super) typing: Mutex<IdSet>,
    pub(super) recovered: Mutex<Vec<u32>>,
    pub(super) inbox_written: Mutex<HashMap<u32, i64>>,
    pub(super) owed_confirmations: Mutex<HashMap<String, std::collections::BTreeSet<u32>>>,
    pub(super) snapshotted: Mutex<std::collections::HashSet<(String, i64)>>,
    pub(super) failures: Mutex<failure::Failures>,
    pub(super) rail_changes: std::sync::atomic::AtomicU64,
    pub(super) sweep_quiet: Mutex<Option<(u64, (i64, i64))>>,
    pub(super) rested: Mutex<HashMap<String, store::Binding>>,
    pub(super) waiting: Mutex<IdLabels>,
    pub(super) urgent: Mutex<std::collections::BTreeSet<u32>>,
    pub(super) restarting: Mutex<std::collections::HashSet<String>>,
    pub(super) inbox: std::sync::OnceLock<Arc<dyn NoteInbox>>,
    pub(super) rail: std::sync::OnceLock<Arc<dyn agents::RailRead>>,
}

impl Drop for Inner {
    fn drop(&mut self) {
        self.work.notify_one();
    }
}

impl Messages {
    pub fn open(dir: &Path, bus: Bus, agents: Arc<dyn Module>) -> Result<Self, OpenError> {
        let env = Env::system(Arc::new(provenance::Touches::in_memory()?));
        let messages = Self::open_with(dir, bus, agents, env)?;
        messages.listen();
        Ok(messages)
    }

    pub fn open_with(
        dir: &Path,
        bus: Bus,
        agents: Arc<dyn Module>,
        env: Env,
    ) -> Result<Self, OpenError> {
        let events = bus.subscribe();
        let mut store = Store::open(dir)?;
        let recovered = store.recover_typed_prompts().map_err(OpenError::from)?;
        let pushes = pushes::Ledger::load(&store.db);
        let work = Arc::clone(&store.work);
        let inner = Arc::new(Inner {
            store: Mutex::new(store),
            agents,
            bus,
            listener_started: std::sync::Once::new(),
            events: Mutex::new(Some(events)),
            touches: env.touches,
            opened: tokio::time::Instant::now(),
            handed: Mutex::default(),
            queued: Mutex::default(),
            clock: env.clock,
            fault: env.fault,
            #[cfg(test)]
            completed: tokio::sync::broadcast::channel(32).0,
            pushes: tokio::sync::Mutex::new(pushes),
            comparing: tokio::sync::Mutex::new(()),
            kept_back: Mutex::default(),
            work,
            delivery: tokio::sync::RwLock::default(),
            typing: Mutex::default(),
            recovered: Mutex::new(recovered),
            inbox_written: Mutex::default(),
            owed_confirmations: Mutex::default(),
            snapshotted: Mutex::default(),
            failures: Mutex::default(),
            waiting: Mutex::default(),
            urgent: Mutex::default(),
            restarting: Mutex::default(),
            rail_changes: std::sync::atomic::AtomicU64::new(0),
            sweep_quiet: Mutex::new(None),
            rested: Mutex::default(),
            inbox: std::sync::OnceLock::new(),
            rail: std::sync::OnceLock::new(),
        });
        Ok(Self { inner })
    }

    pub async fn recover(&self) -> Result<(), Error> {
        let waiting = self.store()?.pending_urgent()?;
        lock(&self.inner.urgent).extend(waiting);
        crate::submitted::settle_answered(&self.inner, None).await?;
        if !resync(&self.inner).await {
            return Err(Error::internal(
                "could not reconcile recovered Message receivers",
            ));
        }
        for node in load_rail_nodes(&self.inner).await? {
            if !ended(&node) {
                delivery::end_left_restart(&self.inner, &node.id)?;
            }
        }
        self.listen();
        Ok(())
    }

    pub fn listen(&self) {
        if tokio::runtime::Handle::try_current().is_ok() {
            start_listener(&self.inner);
        }
    }

    pub async fn clock_pass(&self) -> Option<i64> {
        let pushing = crate::pushes::flush(&self.inner).await;
        let retrying = crate::failure::sweep(&self.inner).await;
        pushing.into_iter().chain(retrying).min()
    }

    pub(super) fn store(&self) -> Result<MutexGuard<'_, Store>, Error> {
        Ok(lock(&self.inner.store))
    }
}

pub(super) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

pub(super) fn trip(inner: &Inner, op: &str) -> Result<(), Error> {
    let _store = lock(&inner.store);
    (inner.fault)(op)
}

pub(super) fn log_failure(op: &str, cause: &str) {
    log::warn!("rupd: messages: {op} failed: {cause}");
}

fn cause_of(panic: Box<dyn std::any::Any + Send>) -> String {
    match panic.downcast::<String>() {
        Ok(text) => *text,
        Err(other) => other
            .downcast_ref::<&str>()
            .map_or_else(|| "panic".to_owned(), |text| (*text).to_owned()),
    }
}

pub(super) async fn guarded<T>(op: &str, fut: impl Future<Output = T> + Send) -> Result<T, Error> {
    struct Guarded<F>(Pin<Box<F>>);
    impl<F: Future> Future for Guarded<F> {
        type Output = Result<F::Output, Error>;
        fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
            match catch_unwind(AssertUnwindSafe(|| self.0.as_mut().poll(cx))) {
                Ok(Poll::Ready(value)) => Poll::Ready(Ok(value)),
                Ok(Poll::Pending) => Poll::Pending,
                Err(panic) => Poll::Ready(Err(Error::Internal(cause_of(panic)))),
            }
        }
    }
    let result = Guarded(Box::pin(fut)).await;
    if let Err(cause) = &result {
        log_failure(op, &cause.to_string());
    }
    result
}
