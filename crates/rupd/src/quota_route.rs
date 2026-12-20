use crate::call_it_a_day::Day;
use crate::*;
use serde_json::Value;

impl Daemon {
    pub fn start_limits(self: &Arc<Self>) {
        let daemon = Arc::downgrade(self);
        tokio::spawn(async move {
            let mut every = tokio::time::interval(std::time::Duration::from_secs(600));
            every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            let mut first = true;
            loop {
                every.tick().await;
                let Some(daemon) = daemon.upgrade() else {
                    break;
                };
                if first || daemon.agents.working() {
                    daemon.agents.refresh_limits();
                }
                first = false;
            }
        });
    }

    pub(crate) fn watch_quota(&self, params: &Value) {
        let (Some(id), Some(payload)) = (
            params.get("id").and_then(Value::as_str),
            params.get("payload"),
        ) else {
            return;
        };
        let Some(until) = agents::claude_code::quota_exhausted(payload, self.agents.now())
            .or_else(|| self.agents.note_spent(id, payload))
        else {
            return;
        };
        self.agents.refresh_limits();
        if !self.context.try_hand(id) {
            return;
        }
        let Ok(day) = self.day() else {
            self.context.release(id);
            return;
        };
        let (id, watch) = (id.to_owned(), Arc::clone(&self.context));
        tokio::spawn(async move {
            if let Err(err) = day.reroute(&id, until).await {
                log::warn!("rupd: quota hand-off of {id}: {}", err.message);
            }
            watch.release(&id);
        });
    }
}

impl Day {
    async fn reroute(&self, id: &str, until: i64) -> Result<(), RpcError> {
        let attempt = self.reports.attempt(id);
        if self.reports.reported(id, attempt.as_deref()) {
            return Ok(());
        }
        let Some((engine, model)) = self.agents.note_quota_exhausted(id, until)? else {
            return Ok(());
        };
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
        let (text, carry) = crate::handoff::with_unread(self.reports.sender.get(), id, note.text);
        let moved = |node: &contracts::agent::RailNode, details: &str| carry.moved(node, details);
        self.agents
            .start_reroute(&ctx, id, &pad, &text, Some(&moved))
            .await
            .map(drop)
    }
}
