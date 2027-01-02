use std::io;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::sync::{mpsc, oneshot};

use crate::Shared;

#[cfg(test)]
pub(crate) mod clock;
#[cfg(test)]
mod tests;

macro_rules! here {
    () => {
        concat!(file!(), ":", line!())
    };
}
pub(crate) use here;

pub(crate) const SLOW: Duration = Duration::from_millis(50);

type Job<S> = (&'static str, Box<dyn FnOnce(&mut S) + Send>);

type Pending<S> = Arc<Mutex<Option<(S, mpsc::Receiver<Job<S>>, Option<Duration>)>>>;

pub(crate) struct Core<S> {
    jobs: mpsc::Sender<Job<S>>,
    pending: Pending<S>,
}

impl<S> Clone for Core<S> {
    fn clone(&self) -> Self {
        Self {
            jobs: self.jobs.clone(),
            pending: Arc::clone(&self.pending),
        }
    }
}

const DEPTH: usize = 1024;

impl Core<()> {
    pub(crate) fn start(limit: Option<Duration>) -> io::Result<Self> {
        Self::start_with((), DEPTH, limit)
    }
}

impl Shared {
    pub(crate) async fn on_core<T: Send + 'static>(
        self: &Arc<Self>,
        site: &'static str,
        work: impl FnOnce(&Shared) -> T + Send + 'static,
    ) -> T {
        let shared = Arc::clone(self);
        let runtime = tokio::runtime::Handle::try_current().ok();
        self.core
            .call(site, move |()| {
                let _entered = runtime.as_ref().map(tokio::runtime::Handle::enter);
                work(&shared)
            })
            .await
    }
}

pub(crate) struct State<'a> {
    shared: &'a Shared,
}

impl<'a> State<'a> {
    pub(crate) fn of(shared: &'a Shared) -> Self {
        Self { shared }
    }

    pub(crate) fn rail(&self) -> crate::locks::RailGuard<'_> {
        self.shared.rail()
    }

    pub(crate) fn runs(&self) -> crate::rail_view::RunsGuard<'_> {
        self.shared.runs()
    }

    pub(crate) fn shared(&self) -> &Shared {
        self.shared
    }
}

impl Shared {
    pub(crate) async fn on_state<T: Send + 'static>(
        self: &Arc<Self>,
        site: &'static str,
        work: impl FnOnce(&State<'_>) -> T + Send + 'static,
    ) -> T {
        Box::pin(self.on_core(site, move |shared| work(&State { shared }))).await
    }
}

impl<S: Send + 'static> Core<S> {
    pub(crate) fn start_with(state: S, depth: usize, limit: Option<Duration>) -> io::Result<Self> {
        let (jobs, queue) = mpsc::channel(depth);
        let pending = Arc::new(Mutex::new(Some((state, queue, limit))));
        Ok(Self { jobs, pending })
    }

    fn wake(&self) {
        let taken = self
            .pending
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take();
        if let Some((state, queue, limit)) = taken {
            let spawned = std::thread::Builder::new()
                .name("rupd-core".into())
                .spawn(move || serve(state, queue, limit));
            if let Err(error) = spawned {
                std::panic::resume_unwind(Box::new(format!("rupd-core did not start: {error}")));
            }
        }
    }

    pub(crate) async fn call<T: Send + 'static>(
        &self,
        site: &'static str,
        work: impl FnOnce(&mut S) -> T + Send + 'static,
    ) -> T {
        #[cfg(test)]
        let frozen = clock::frozen();
        #[cfg(not(test))]
        let frozen = false;
        #[cfg(any(test, feature = "test-support"))]
        #[expect(
            clippy::disallowed_methods,
            reason = "tokio holds a paused clock still only while a blocking task runs"
        )]
        let _clock_waits = (!frozen).then(|| {
            let (keep_open, released) = std::sync::mpsc::channel::<()>();
            tokio::task::spawn_blocking(move || released.recv());
            keep_open
        });
        self.wake();
        let (reply, answer) = oneshot::channel();
        let job: Job<S> = (
            site,
            Box::new(move |state| {
                let _ = reply.send(work(state));
            }),
        );
        let sent = self.jobs.send(job).await;
        match (sent, answer.await) {
            (Ok(()), Ok(done)) => done,
            _ => std::panic::resume_unwind(Box::new(format!(
                "rupd-core stopped, called from {site}"
            ))),
        }
    }
}

pub(crate) fn thread_cpu() -> Duration {
    let at = rustix::time::clock_gettime(rustix::time::ClockId::ThreadCPUTime);
    Duration::new(
        u64::try_from(at.tv_sec).unwrap_or(0),
        u32::try_from(at.tv_nsec).unwrap_or(0),
    )
}

pub(crate) fn serve<S>(state: S, queue: mpsc::Receiver<Job<S>>, limit: Option<Duration>) {
    serve_timed(state, queue, limit, thread_cpu);
}

pub(crate) fn serve_timed<S>(
    mut state: S,
    mut queue: mpsc::Receiver<Job<S>>,
    limit: Option<Duration>,
    cpu: impl Fn() -> Duration,
) {
    while let Some((site, work)) = queue.blocking_recv() {
        let began = cpu();
        work(&mut state);
        if let Some(limit) = limit {
            let took = cpu().saturating_sub(began);
            assert!(
                took <= limit,
                "rupd-core closure from {site} kept the owner {took:?}, over {limit:?}"
            );
        }
    }
}
