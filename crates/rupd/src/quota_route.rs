use crate::call_it_a_day::Day;
use crate::*;
use serde_json::Value;

impl Daemon {
    pub fn start_limits(self: &Arc<Self>) {
        let daemon = Arc::downgrade(self);
        tokio::spawn(read_limits_every(
            std::time::Duration::from_secs(600),
            move || {
                let daemon = daemon.upgrade();
                async move {
                    let daemon = daemon?;
                    Some((daemon.agents.working().await, daemon))
                }
            },
            |daemon| daemon.agents.refresh_limits(),
        ));
    }

    pub(crate) async fn watch_quota(&self, params: &Value) {
        let (Some(id), Some(payload)) = (
            params.get("id").and_then(Value::as_str),
            params.get("payload"),
        ) else {
            return;
        };
        let now = self.agents.now();
        let until = match agents::claude_code::quota_exhausted(payload, now)
            .or_else(|| agents::agy_quota_exhausted(payload, now))
        {
            Some(until) => Some(until),
            None => self.agents.note_spent(id, payload).await,
        };
        let Some(until) = until else {
            return;
        };
        self.agents.refresh_limits();
        if !self.rerouting.lock().insert(id.to_owned()) {
            return;
        }
        let Ok(day) = self.day() else {
            self.rerouting.lock().remove(id);
            return;
        };
        let (id, rerouting) = (id.to_owned(), Arc::clone(&self.rerouting));
        tokio::spawn(async move {
            if let Err(err) = day.reroute(&id, until).await {
                log::warn!("rupd: quota hand-off of {id}: {}", err.message);
            }
            rerouting.lock().remove(&id);
        });
    }
}

async fn read_limits_every<D, F: Future<Output = Option<(bool, D)>>>(
    period: std::time::Duration,
    state: impl Fn() -> F,
    read: impl Fn(&D),
) {
    let mut every = tokio::time::interval(period);
    every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut first = true;
    loop {
        every.tick().await;
        let Some((working, daemon)) = state().await else {
            break;
        };
        if first || working {
            read(&daemon);
        }
        first = false;
    }
}

impl Day {
    async fn reroute(&self, id: &str, until: i64) -> Result<(), RpcError> {
        if self.jobs.current_reported(id) {
            return Ok(());
        }
        let Some((engine, model)) = self.agents.note_quota_exhausted(id, until).await? else {
            return Ok(());
        };
        if self.agents.is_door(id).await {
            return Ok(());
        }
        let _continuing = self.agents.continuing(id);
        let pad = format!("note-{id}");
        let read = self
            .reader
            .call::<contracts::pad::Pad>("pad", "pad.read", json!({"name": pad}), Actor::user())
            .await;
        let note = match read {
            Ok(note) => note,
            Err(err) if err.code == rpc::code::NOT_FOUND => {
                let text = format!(
                    "Stopped at: {engine} {model} reached its limit, and ran no more.\n\
                     Next step: read the work order and what the worktree holds, then continue.\n\
                     Open questions: none.\n\
                     Decisions: none."
                );
                self.reader
                    .call(
                        "pad",
                        "pad.create",
                        json!({"name": pad, "text": text}),
                        Actor::user(),
                    )
                    .await?
            }
            Err(err) => return Err(err),
        };
        self.call("agent.stop", json!({"id": id})).await?;
        let ctx = Ctx {
            actor: Actor::user(),
            bus: self.bus.clone(),
            touches: self.touches(),
        };
        let order = self.agents.order_of_successor(id).await?;
        let (text, carry) =
            crate::handoff::with_unread(self.jobs.sender.get(), id, order.as_deref(), note.text);
        let moved = |node: &contracts::agent::RailNode, details: &str| carry.moved(node, details);
        self.agents
            .start_reroute(&ctx, id, &pad, &text, Some(&moved))
            .await
            .map(drop)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    #[tokio::test(start_paused = true)]
    async fn ar8_readings_refresh_on_start_every_ten_minutes_while_working_and_after_a_limit_error()
    {
        let reads = Arc::new(AtomicUsize::new(0));
        let working = Arc::new(AtomicBool::new(false));
        let period = std::time::Duration::from_secs(600);
        let task = tokio::spawn(read_limits_every(
            period,
            {
                let working = Arc::clone(&working);
                move || std::future::ready(Some((working.load(Ordering::SeqCst), ())))
            },
            {
                let reads = Arc::clone(&reads);
                move |()| {
                    reads.fetch_add(1, Ordering::SeqCst);
                }
            },
        ));
        tokio::task::yield_now().await;
        assert_eq!(reads.load(Ordering::SeqCst), 1);
        tokio::time::sleep(period * 3).await;
        assert_eq!(reads.load(Ordering::SeqCst), 1);
        working.store(true, Ordering::SeqCst);
        tokio::time::sleep(period).await;
        assert_eq!(reads.load(Ordering::SeqCst), 2);
        task.abort();
    }
}
