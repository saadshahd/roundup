use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use backon::{BackoffBuilder, ExponentialBackoff, ExponentialBuilder};
use contracts::agent::ExtensionState;
use contracts::extension::{Capability, StopReason};
use contracts::{Actor, EventData};
use rpc::RpcError;
use tokio::task::JoinHandle;
use tokio::time::Instant;

use super::{Host, Loaded, record};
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
    Waiting { until: Instant, code: Option<i32> },
    Refused { cause: String },
    UserStopped,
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
            Self::Waiting { until, code } => (
                ExtensionState::Restarting,
                format!(
                    "Restarting in {} s, exited ({})",
                    seconds(until),
                    code.map_or_else(|| "killed".into(), |code| code.to_string())
                ),
            ),
            Self::Refused { cause } => (ExtensionState::Refused, format!("Refused: {cause}")),
            Self::UserStopped => (ExtensionState::Stopped, "Stopped by you".into()),
        }
    }
}

pub(super) struct Holds {
    path: Option<PathBuf>,
    kept: parking_lot::Mutex<BTreeSet<String>>,
}

impl Holds {
    pub(super) fn load(path: Option<PathBuf>) -> Self {
        Self {
            path,
            kept: parking_lot::Mutex::default(),
        }
    }

    pub(super) fn holds(&self, folder: &str) -> bool {
        match &self.path {
            Some(path) => record::read::<BTreeSet<String>>(path).contains(folder),
            None => self.kept.lock().contains(folder),
        }
    }

    fn set(&self, folder: &str, stopped_set: bool) -> std::io::Result<()> {
        let change = |stopped: &mut BTreeSet<String>| {
            if stopped_set {
                stopped.insert(folder.to_owned())
            } else {
                stopped.remove(folder)
            }
        };
        match &self.path {
            Some(path) => record::update(path, change),
            None => {
                change(&mut self.kept.lock());
                Ok(())
            }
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
    }

    pub(super) fn running(&self, folder: &str) {
        if let Some(supervision) = self.state.lock().supervised.get_mut(folder) {
            supervision.mark_running();
        }
    }

    pub(super) fn hold(&self, folder: &str) {
        let mut state = self.state.lock();
        let supervision = state
            .supervised
            .entry(folder.to_owned())
            .or_insert_with(Supervision::new);
        supervision.cancel_timer();
        supervision.phase = Phase::UserStopped;
    }

    pub(super) fn after_exit(&self, daemon: &Arc<Daemon>, folder: &str, code: Option<i32>) {
        self.wait_for_timer(daemon, folder, |wait| Phase::Waiting {
            until: Instant::now() + wait,
            code,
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
        if matches!(supervision.phase, Phase::UserStopped) {
            return;
        }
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
            let path = self.dir.join(folder);
            if let Some(print) = super::manifest::fingerprint(&path) {
                self.load(daemon, folder.to_owned(), path, print).await;
            }
        })
    }

    pub(super) fn daemon(&self) -> Result<Arc<Daemon>, RpcError> {
        self.daemon
            .lock()
            .upgrade()
            .ok_or_else(|| RpcError::internal("the Daemon is closing"))
    }

    fn service_folder(&self, folder: &str) -> Result<(), RpcError> {
        match self.state.lock().loaded.get(folder) {
            None => Err(RpcError::not_found(format!("Extension {folder}"))),
            Some(loaded) if !Self::is_service(loaded) => Err(RpcError::conflict(format!(
                "{} is not a service Extension; it is not supervised",
                loaded.name
            ))),
            Some(_) => Ok(()),
        }
    }

    fn set_hold(&self, folder: &str, stopped_set: bool) -> Result<(), RpcError> {
        self.holds
            .set(folder, stopped_set)
            .map_err(RpcError::internal)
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

    pub(crate) async fn stop_stopped(&self, folder: &str) -> Result<(), RpcError> {
        self.service_folder(folder)?;
        let daemon = self.daemon()?;
        self.set_hold(folder, true)?;
        self.hold(folder);
        daemon.bus.emit(Actor::daemon(), EventData::RailChanged);
        if let Some(child) = self.take_live(&daemon, folder) {
            child.end(StopReason::User).await;
        }
        Ok(())
    }

    pub(crate) async fn start_stopped(&self, folder: &str) -> Result<(), RpcError> {
        self.service_folder(folder)?;
        if !self.holds.holds(folder) {
            return Ok(());
        }
        self.restart(folder).await
    }

    pub(crate) async fn restart(&self, folder: &str) -> Result<(), RpcError> {
        self.service_folder(folder)?;
        let daemon = self.daemon()?;
        self.set_hold(folder, false)?;
        if let Some(supervision) = self.state.lock().supervised.get_mut(folder) {
            supervision.backoff = waits();
        }
        let _one = self.scanning.lock().await;
        self.reload(&daemon, folder).await;
        Ok(())
    }
}
