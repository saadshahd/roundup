use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;

use backon::{BackoffBuilder, ExponentialBackoff, ExponentialBuilder};
use contracts::agent::ExtensionState;
use contracts::extension::Capability;
use rpc::RpcError;
use tokio::task::JoinHandle;
use tokio::time::Instant;

use super::child::Exit;
use super::{Host, Loaded};
use crate::Daemon;

const FIRST_WAIT: Duration = Duration::from_secs(1);
const MAX_WAIT: Duration = Duration::from_secs(30);
const HEALTHY: Duration = Duration::from_secs(60);

pub(crate) fn waits() -> ExponentialBackoff {
    ExponentialBuilder::default()
        .with_min_delay(FIRST_WAIT)
        .with_factor(2.0)
        .with_max_delay(MAX_WAIT)
        .with_max_times(usize::MAX)
        .build()
}

pub(crate) fn next_wait(backoff: &mut ExponentialBackoff, ran: Duration) -> Duration {
    if ran >= HEALTHY {
        *backoff = waits();
    }
    backoff.next().unwrap_or(MAX_WAIT)
}

pub(super) enum Phase {
    Starting,
    Running,
    Waiting { until: Instant, exit: Exit },
    Refused { cause: String },
}

pub(super) struct Supervision {
    pub(super) phase: Phase,
    backoff: ExponentialBackoff,
    started: Instant,
    timer: Option<JoinHandle<()>>,
}

impl Supervision {
    fn new() -> Self {
        Self {
            phase: Phase::Starting,
            backoff: waits(),
            started: Instant::now(),
            timer: None,
        }
    }

    #[cfg(test)]
    pub(super) fn for_test() -> Self {
        let mut supervision = Self::new();
        supervision.mark_running();
        supervision
    }

    pub(super) fn mark_running(&mut self) {
        self.phase = Phase::Running;
        self.started = Instant::now();
    }

    pub(super) fn exit_wait(&mut self) -> Duration {
        let ran = if matches!(self.phase, Phase::Running) {
            self.started.elapsed()
        } else {
            Duration::ZERO
        };
        next_wait(&mut self.backoff, ran)
    }

    fn cancel_timer(&mut self) {
        if let Some(timer) = self.timer.take() {
            timer.abort();
        }
    }
}

impl Drop for Supervision {
    fn drop(&mut self) {
        self.cancel_timer();
    }
}

impl Phase {
    pub(super) fn read(&self) -> (ExtensionState, String) {
        let seconds = |until: &Instant| {
            until
                .saturating_duration_since(Instant::now())
                .as_millis()
                .div_ceil(1000)
        };
        match self {
            Self::Starting => (ExtensionState::Starting, "Starting".into()),
            Self::Running => (ExtensionState::Running, "Running".into()),
            Self::Waiting { until, exit } => (
                ExtensionState::Restarting,
                format!("Restarting in {} s, {exit}", seconds(until)),
            ),
            Self::Refused { cause } => (ExtensionState::Refused, format!("Refused: {cause}")),
        }
    }
}

impl Host {
    pub(super) fn is_service(loaded: &Loaded) -> bool {
        loaded.granted.contains(&Capability::Service)
    }

    pub(super) fn begin(&self, folder: &str) {
        let mut state = self.state.lock();
        let supervision = state
            .supervised
            .entry(folder.to_owned())
            .or_insert_with(Supervision::new);
        supervision.cancel_timer();
        supervision.phase = Phase::Starting;
        if let Some(loaded) = state.loaded.get_mut(folder) {
            loaded.off = false;
        }
    }

    pub(super) fn running(&self, folder: &str) {
        if let Some(supervision) = self.state.lock().supervised.get_mut(folder) {
            supervision.mark_running();
        }
    }

    pub(super) fn after_exit(&self, daemon: &Arc<Daemon>, folder: &str, exit: Exit) {
        self.wait_for_timer(daemon, folder, |wait| Phase::Waiting {
            until: Instant::now() + wait,
            exit,
        });
    }

    pub(super) fn refuse(&self, daemon: &Arc<Daemon>, folder: &str, cause: String) {
        self.wait_for_timer(daemon, folder, |_| Phase::Refused { cause });
    }

    fn wait_for_timer(
        &self,
        daemon: &Arc<Daemon>,
        folder: &str,
        phase: impl FnOnce(Duration) -> Phase,
    ) {
        let mut state = self.state.lock();
        let Some(supervision) = state.supervised.get_mut(folder) else {
            return;
        };
        let wait = supervision.exit_wait();
        supervision.phase = phase(wait);
        supervision.cancel_timer();
        let (daemon, folder) = (Arc::clone(daemon), folder.to_owned());
        supervision.timer = Some(tokio::spawn(async move {
            tokio::time::sleep(wait).await;
            daemon.extensions.revive(&daemon, &folder).await;
        }));
    }

    async fn revive(&self, daemon: &Arc<Daemon>, folder: &str) {
        let _one = self.scanning.lock().await;
        {
            let mut state = self.state.lock();
            let Some(supervision) = state.supervised.get_mut(folder) else {
                return;
            };
            if !matches!(
                supervision.phase,
                Phase::Waiting { .. } | Phase::Refused { .. }
            ) {
                return;
            }
            drop(supervision.timer.take());
        }
        self.reload(daemon, folder).await;
    }

    fn reload<'a>(
        &'a self,
        daemon: &'a Arc<Daemon>,
        folder: &'a str,
    ) -> std::pin::Pin<Box<dyn Future<Output = ()> + Send + 'a>> {
        Box::pin(async move {
            let named = BTreeSet::from([folder.to_owned()]);
            for (name, (path, print)) in self.discover_named(&named) {
                self.load(daemon, name, path, print).await;
            }
        })
    }

    pub(super) fn daemon(&self) -> Result<Arc<Daemon>, RpcError> {
        self.daemon
            .lock()
            .upgrade()
            .ok_or_else(|| RpcError::internal("the Daemon is closing"))
    }

    pub(super) fn take_live(&self, daemon: &Daemon, folder: &str) -> Option<Arc<super::Child>> {
        let child = {
            let mut state = self.state.lock();
            let loaded = state.loaded.get_mut(folder)?;
            loaded.shown = None;
            loaded.declared.clear();
            loaded.live.take()
        };
        if child.is_some() {
            self.reconcile(daemon, true);
            self.publish(daemon);
        }
        child
    }
}
