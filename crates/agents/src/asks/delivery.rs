//! A41: one worker per Door types each queued routed part, bounded by A9543a.
use super::*;

impl Intake {
    pub(super) fn wake(self: &Arc<Self>, ctx: &Ctx, workstream: &str) -> Result<(), RpcError> {
        let mut doors = lock(&self.doors, "Ask workers")?;
        if !doors.insert(workstream.into()) {
            return Ok(());
        }
        let shared = self.clone();
        let ctx = user_ctx(ctx);
        let workstream = workstream.to_owned();
        tokio::spawn(async move {
            if let Err(err) = shared.deliver(&ctx, &workstream).await {
                log::warn!("agents: Ask Door worker {workstream}: {err}");
            }
        });
        Ok(())
    }

    pub(super) async fn deliver(
        self: &Arc<Self>,
        ctx: &Ctx,
        workstream: &str,
    ) -> Result<(), RpcError> {
        loop {
            // notify_waiters reaches this registration even before it is polled.
            // Subscribe before prompt's authoritative admission, including no-write BUSY.
            let observed = self.agents.shared.events.observed.notified();
            let pending = {
                // Same lock order as wake/finish so a concurrent enqueue cannot lose its wake.
                let mut doors = lock(&self.doors, "Ask workers")?;
                let next = self.store()?.next_queued(workstream)?;
                if next.is_none() {
                    doors.remove(workstream);
                }
                next
            };
            let Some((id, ord, mut part)) = pending else {
                return Ok(());
            };
            // Removal settles its Rail deletion before a queued part reports its cause.
            // A closing Attempt never grants input admission.
            if self
                .agents
                .shared
                .runs()
                .slot(workstream)
                .is_some_and(Slot::closing)
            {
                observed.await;
                continue;
            }
            let node = self.agents.shared.node(workstream);
            let result: Result<(), String> = match node {
                Err(_) => Err("the Workstream was removed".to_owned()),
                Ok(node) => {
                    if node.terminal_id().is_none() {
                        match self
                            .agents
                            .start_door(
                                ctx,
                                StartDoorParams {
                                    prompt: None,
                                    cols: None,
                                    rows: None,
                                    id: workstream.into(),
                                    model: None,
                                    effort: None,
                                    engine: None,
                                    permission_mode: None,
                                },
                            )
                            .await
                        {
                            Ok(started) => {
                                if let Some(attempt) = started.attempt() {
                                    match self
                                        .agents
                                        .first_steer_completion(workstream, &attempt)
                                        .await
                                    {
                                        Ok(_) => continue,
                                        Err(err) => {
                                            self.fail(&id, ord, part, err.to_string())?;
                                            continue;
                                        }
                                    }
                                }
                            }
                            Err(err) => {
                                let reason = if self.agents.shared.node(workstream).is_err() {
                                    "the Workstream was removed".to_owned()
                                } else {
                                    err.message
                                };
                                self.fail(&id, ord, part, reason)?;
                                continue;
                            }
                        }
                    }
                    // Claim before prompt. BUSY guarantees no bytes and is the only retry.
                    part.state = State::Typed;
                    if !self.store()?.update(&id, ord, &part, State::Queued)? {
                        continue;
                    }
                    let intake = self.clone();
                    let ask_id = id.clone();
                    match self
                        .agents
                        .shared
                        .prompt(
                            workstream,
                            &part.text,
                            None,
                            true,
                            false,
                            Some(crate::PromptRecord {
                                attempt: None,
                                revision: None,
                                written: Some(Arc::new(move |_| intake.emit(&ask_id).map(|_| ()))),
                                retry_enter: false,
                            }),
                        )
                        .await
                        .map_err(PromptError::from)
                    {
                        Ok(()) => {
                            lock(&self.queued_since, "Ask queue clock")?.remove(&(id, ord));
                            continue;
                        }
                        Err(PromptError::Busy { .. }) => {
                            part.state = State::Queued;
                            self.store()?.update(&id, ord, &part, State::Typed)?;
                            #[cfg(test)]
                            self.before_wait();
                            let since = *lock(&self.queued_since, "Ask queue clock")?
                                .entry((id.clone(), ord))
                                .or_insert_with(tokio::time::Instant::now);
                            let deadline = since + QUEUED_BOUND;
                            if tokio::time::timeout_at(deadline, observed).await.is_err() {
                                let name = self
                                    .agents
                                    .shared
                                    .rail()
                                    .name_or_gone(workstream)
                                    .map_err(|err| RpcError::internal(err.to_string()))?;
                                self.fail(
                                    &id,
                                    ord,
                                    part,
                                    format!(
                                        "{name} is still working; it did not take this in 5 minutes"
                                    ),
                                )?;
                            }
                            continue;
                        }
                        Err(PromptError::NotFound { .. }) => {
                            Err("the Door ended before this reached it".into())
                        }
                        Err(err) => Err(err.to_string()),
                    }
                }
            };
            if let Err(reason) = result {
                self.fail(&id, ord, part, reason)?;
            }
        }
    }

    pub(super) fn fail(
        &self,
        id: &str,
        ord: usize,
        mut part: Part,
        reason: String,
    ) -> Result<(), RpcError> {
        let from = part.state;
        part.state = State::Failed;
        part.reason = Some(reason);
        lock(&self.queued_since, "Ask queue clock")?.remove(&(id.to_owned(), ord));
        if self.store()?.update(id, ord, &part, from)? {
            self.emit(id)?;
        }
        Ok(())
    }
}
