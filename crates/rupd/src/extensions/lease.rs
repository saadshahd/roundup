use std::sync::Arc;
use std::time::{Duration, Instant};

use contracts::Actor;
use contracts::extension::{Capability, TodoEvent};
use rpc::RpcError;

use super::Host;
use todos::Notice;

use super::node::node_id;
use crate::Daemon;
use crate::github_channel::{Channel, read_before_lapse};

const TICK: Duration = Duration::from_secs(5);

const MAX_TICK: Duration = Duration::from_secs(10);

struct Judge<'a> {
    host: &'a Host,
}

impl todos::Judge for Judge<'_> {
    fn connected(&self, holder: &Actor) -> bool {
        self.host.is_live(&holder.id)
    }

    fn report_waits(&self, _lease: &todos::Lease) -> bool {
        false
    }
}

impl Host {
    pub(crate) fn may_own_todos(&self, actor_id: &str) -> bool {
        self.state.lock().loaded.iter().any(|(dir, loaded)| {
            node_id(dir) == actor_id && loaded.granted.contains(&Capability::TodosOwn)
        })
    }

    pub(crate) fn owner_refusal(&self, actor_id: &str) -> String {
        let state = self.state.lock();
        if state.loaded.keys().any(|dir| node_id(dir) == actor_id) {
            return format!("extension {actor_id} lacks todos.own");
        }
        if state.loaded.keys().any(|dir| dir == actor_id) {
            return format!(
                "unknown extension id \"{actor_id}\"; the id is \"{}\"",
                node_id(actor_id)
            );
        }
        format!("unknown extension id \"{actor_id}\"")
    }

    pub(super) fn is_live(&self, actor_id: &str) -> bool {
        self.state
            .lock()
            .loaded
            .iter()
            .any(|(dir, loaded)| node_id(dir) == actor_id && loaded.live.is_some())
    }

    async fn read_before_lapse(&self, daemon: &Daemon, ctx: &rpc::Ctx, millis: u64) {
        let due: Vec<todos::Lease> = match daemon.todos.leases() {
            Ok(leases) => leases
                .into_iter()
                .filter(|lease| {
                    !self.is_live(&lease.holder.id)
                        && lease.idle_ms.saturating_add(millis) >= todos::LEASE_MS
                })
                .collect(),
            Err(_) => return,
        };
        if due.is_empty() {
            return;
        }
        let read = async {
            let reports = todos::Reports::open(&daemon.data_dir).map_err(RpcError::internal)?;
            let mut channel = Channel::with_gh(
                daemon.project.clone(),
                crate::github::program(),
                crate::github_channel::EVERY,
            );
            read_before_lapse(
                &mut channel,
                &reports,
                &super::ci_rail::OnRail(daemon),
                ctx,
                &due,
            )
            .await?;
            Ok::<_, RpcError>(reports.take_told())
        };
        match read.await {
            Ok(told) => {
                for notice in told {
                    self.tell(daemon, notice).await;
                }
            }
            Err(err) => log::warn!("CI reports not read before the lease lapsed: {err}"),
        }
    }

    pub(crate) async fn tick_leases(&self, daemon: &Daemon, elapsed: Duration) {
        let ctx = daemon.ctx(Actor::daemon());
        let millis = u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX);
        self.read_before_lapse(daemon, &ctx, millis).await;
        let lapsed = match daemon.todos.advance(&ctx, millis, &Judge { host: self }) {
            Ok(lapsed) => lapsed,
            Err(err) => {
                log::warn!("todo leases not advanced: {err}");
                return;
            }
        };
        for each in lapsed {
            self.tell(
                daemon,
                Notice {
                    holder: each.holder,
                    todo: each.todo.id,
                    hold: each.hold,
                    event: TodoEvent::Lapsed,
                    answer: None,
                    ready: None,
                    pr: None,
                },
            )
            .await;
        }
    }

    pub(crate) async fn tell_notices(&self, daemon: &Daemon) {
        for notice in daemon.todos.take_notices() {
            self.tell(daemon, notice).await;
        }
    }

    pub(super) fn run_leases(daemon: Arc<Daemon>) {
        tokio::spawn(async move {
            let mut last = Instant::now();
            let mut tick = tokio::time::interval(TICK);
            tick.tick().await;
            loop {
                tick.tick().await;
                let _busy = rpc::busy::pass("lease_tick");
                let now = Instant::now();
                let elapsed = now.duration_since(last).min(MAX_TICK);
                last = now;
                daemon.extensions.tick_leases(&daemon, elapsed).await;
            }
        });
    }
}
