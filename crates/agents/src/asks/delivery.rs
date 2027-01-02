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
                if let Ok(mut doors) = shared.doors.lock() {
                    doors.remove(&workstream);
                }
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
            let observed = self.agents.shared.events.observed.notified();
            let pending = self
                .stored(|store| {
                    let mut doors = lock(&self.doors, "Ask workers")?;
                    let next = store.next_queued(workstream)?;
                    if next.is_none() {
                        doors.remove(workstream);
                    }
                    Ok(next)
                })
                .await?;
            let Some((id, ord, mut part)) = pending else {
                return Ok(());
            };
            let (closing, working) = {
                let key = workstream.to_owned();
                self.agents
                    .shared
                    .on_state(here!(), move |state| {
                        let runs = state.runs();
                        let slot = runs.slot(&key);
                        (
                            slot.is_some_and(Slot::closing),
                            matches!(slot, Some(Slot::Running(run))
                                if !run.ended() && !run.view().ended && run.refuses_a_steer()),
                        )
                    })
                    .await
            };
            if closing {
                observed.await;
                continue;
            }
            if working {
                self.stay_queued(workstream, &id, ord, part, observed)
                    .await?;
                continue;
            }
            let node = self.agents.shared.node_on_core(workstream).await;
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
                                            self.fail(&id, ord, part, err.to_string()).await?;
                                            continue;
                                        }
                                    }
                                }
                            }
                            Err(err) => {
                                let reason =
                                    if self.agents.shared.node_on_core(workstream).await.is_err() {
                                        "the Workstream was removed".to_owned()
                                    } else {
                                        err.message
                                    };
                                self.fail(&id, ord, part, reason).await?;
                                continue;
                            }
                        }
                    }
                    part.state = State::Typed;
                    part.reason = Some(store::UNCONFIRMED.to_owned());
                    if !self.update(&id, ord, &part, State::Queued).await? {
                        continue;
                    }
                    let intake = self.clone();
                    let ask_id = id.clone();
                    match self
                        .agents
                        .shared
                        .clone()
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
                            part.reason = None;
                            self.update(&id, ord, &part, State::Typed).await?;
                            lock(&self.queued_since, "Ask queue clock")?.remove(&(id, ord));
                            continue;
                        }
                        Err(PromptError::Busy { .. }) => {
                            part.state = State::Queued;
                            part.reason = None;
                            self.update(&id, ord, &part, State::Typed).await?;
                            self.stay_queued(workstream, &id, ord, part, observed)
                                .await?;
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
                self.fail(&id, ord, part, reason).await?;
            }
        }
    }

    async fn stay_queued(
        &self,
        workstream: &str,
        id: &str,
        ord: usize,
        part: Part,
        observed: tokio::sync::futures::Notified<'_>,
    ) -> Result<(), RpcError> {
        #[cfg(test)]
        self.before_wait();
        let since = *lock(&self.queued_since, "Ask queue clock")?
            .entry((id.to_owned(), ord))
            .or_insert_with(tokio::time::Instant::now);
        if tokio::time::timeout_at(since + QUEUED_BOUND, observed)
            .await
            .is_err()
        {
            let key = workstream.to_owned();
            let name = self
                .agents
                .shared
                .on_state(here!(), move |state| state.rail().name_or_gone(&key))
                .await
                .map_err(|err| RpcError::internal(err.to_string()))?;
            self.fail(
                id,
                ord,
                part,
                format!("{name} is still working; it did not take this in 5 minutes"),
            )
            .await?;
        }
        Ok(())
    }

    pub(super) async fn fail(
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
        if self.update(id, ord, &part, from).await? {
            self.emit(id)?;
        }
        Ok(())
    }
}
