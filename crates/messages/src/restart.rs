use super::*;
use crate::delivery::{End, Receiver};
use store::{ENDED, FirstPrompt};

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub enum SessionRestart {
    Reserved,
    Starting,
    Started { attempt: String },
    Typing { attempt: String },
    Acknowledged { attempt: String },
    Released { attempt: String },
}

impl Messages {
    pub fn session_restart(
        &self,
        agent: &str,
        key: &str,
    ) -> Result<Option<(Option<String>, SessionRestart)>, Error> {
        let store = self.store()?;
        let Some(restart) = store.restart(agent, key)? else {
            return Ok(None);
        };
        let state: Option<String> = store
            .db
            .query_row(
                "SELECT session FROM message_restarts WHERE agent=? AND key=?",
                rusqlite::params![agent, key],
                |row| row.get(0),
            )
            .map_err(Error::internal)?;
        Ok(Some((
            restart.prompt.body().map(str::to_owned),
            state
                .map(|s| serde_json::from_str(&s))
                .transpose()
                .map_err(Error::internal)?
                .unwrap_or(SessionRestart::Reserved),
        )))
    }

    pub fn set_session_restart(
        &self,
        agent: &str,
        key: &str,
        state: SessionRestart,
    ) -> Result<(), Error> {
        self.store()?
            .db
            .execute(
                "UPDATE message_restarts SET session=? WHERE agent=? AND key=?",
                rusqlite::params![
                    serde_json::to_string(&state).map_err(Error::internal)?,
                    agent,
                    key
                ],
            )
            .map_err(Error::internal)?;
        Ok(())
    }

    pub async fn reserve_restart(
        &self,
        agent: &str,
        key: &str,
        first_prompt: Option<&str>,
    ) -> Result<(), Error> {
        if key.is_empty() || first_prompt.is_some_and(|p| p.is_empty() || p.len() > MAX_BODY_BYTES)
        {
            return Err(Error::invalid_params(
                "empty restart key or invalid first prompt",
            ));
        }
        let _delivery = self.inner.delivery.write().await;
        let previous = self.store()?.restart(agent, key)?;
        if let Some(previous) = previous {
            if previous.prompt.body() != first_prompt {
                return Err(Error::conflict("restart first prompt changed"));
            }
            self.store()?.hold_restart_again(agent, key)?;
            lock(&self.inner.restarting).insert(agent.to_owned());
            return Ok(());
        }
        let nodes = load_rail_nodes(&self.inner).await?;
        let node = nodes
            .iter()
            .find(|n| n.id == agent)
            .ok_or_else(|| Error::not_found(agent))?;
        if let Some(prompt) = first_prompt {
            let retained_target = match node.kind() {
                contracts::agent::NodeKind::Workstream => true,
                contracts::agent::NodeKind::Agent => {
                    node.mode_prompt().as_deref() == Some(prompt)
                        && node.parent.as_deref().is_none_or(|parent| {
                            nodes.iter().any(|n| n.id == parent && n.parent.is_none())
                        })
                }
                contracts::agent::NodeKind::Group | contracts::agent::NodeKind::Extension => false,
            };
            if !retained_target {
                return Err(Error::invalid_params(
                    "first prompt note requires a Workstream or a root Mode Agent with the saved prompt",
                ));
            }
        }
        let mut store = self.store()?;
        accept_reservation(&self.inner, &mut store, node)?;
        store.atomically(|s| s.reserve_restart(agent, key, binding(node).0, first_prompt))?;
        lock(&self.inner.restarting).insert(agent.to_owned());
        Ok(())
    }

    pub fn leave_restart(&self, agent: &str) {
        lock(&self.inner.restarting).remove(agent);
    }

    pub async fn take_over_restart(&self, agent: &str, key: &str) -> Result<(), Error> {
        let _delivery = self.inner.delivery.write().await;
        self.store()?
            .db
            .execute(
                "UPDATE message_restarts SET released=? WHERE agent=? AND key!=? AND released IS NULL",
                rusqlite::params![ENDED, agent, key],
            )
            .map_err(Error::internal)?;
        self.store()?
            .db
            .execute(
                "DELETE FROM message_retirements WHERE agent=? AND completed=0",
                [agent],
            )
            .map_err(Error::internal)?;
        Ok(())
    }

    pub async fn free_restart(&self, agent: &str, key: &str) -> Result<(), Error> {
        let _delivery = self.inner.delivery.write().await;
        self.store()?
            .db
            .execute(
                "DELETE FROM message_restarts WHERE agent=? AND key=? AND released IS NULL AND note IS NULL",
                rusqlite::params![agent, key],
            )
            .map_err(Error::internal)?;
        self.store()?.carry_pending(agent)?;
        nudge(&self.inner, agent).await;
        Ok(())
    }

    pub async fn record_restart_prompt(
        &self,
        agent: &str,
        key: &str,
        attempt: &str,
    ) -> Result<Message, Error> {
        let _delivery = self.inner.delivery.write().await;
        let ordinal = parse_attempt(attempt)?;
        let previous = self.store()?.restart(agent, key)?;
        if let Some(restart) = previous
            && let Some(id) = restart.prompt.note()
        {
            let store = self.store()?;
            if store.bound(id)?.0 != ordinal {
                return Err(Error::conflict("first prompt recorded for another Attempt"));
            }
            if matches!(restart.prompt, FirstPrompt::Published { .. }) {
                return store
                    .get(id)?
                    .ok_or_else(|| Error::internal("restart note missing"));
            }
        }
        let at = (ordinal, 0);
        let mut store = self.store()?;
        let restart = store
            .restart(agent, key)?
            .ok_or_else(|| Error::conflict("restart not reserved"))?;
        if ordinal <= restart.before {
            return Err(Error::conflict(
                "first prompt acknowledgement predates restart",
            ));
        }
        let body = restart
            .prompt
            .body()
            .ok_or_else(|| Error::conflict("no reserved first prompt"))?
            .to_owned();
        (self.inner.fault)("record_restart_prompt")?;
        let message = store.atomically(|s| {
            if let Some(id) = restart.prompt.note() {
                return s
                    .get(id)?
                    .ok_or_else(|| Error::internal("restart note missing"));
            }
            let message = s.insert(
                &Actor::user(),
                agent,
                MessageKind::Note,
                &body,
                None,
                MessageStatus::Delivered,
                None,
                (self.inner.clock)(),
                at,
                &crate::pushes::Payload::Note,
            )?;
            s.record_restart_note(agent, key, message.id)?;
            Ok(message)
        })?;
        if !matches!(restart.prompt, FirstPrompt::Published { .. }) {
            let item = item(message.id);
            let wrote = self
                .inner
                .touches
                .history(&item)
                .map_err(Error::internal)?
                .iter()
                .any(|t| t.verb == Verb::Wrote && t.actor == Actor::user());
            if !wrote {
                self.inner
                    .touches
                    .record(&Actor::user(), Verb::Wrote, &item)
                    .map_err(Error::internal)?;
            }
            (self.inner.fault)("publish_restart_prompt")?;
            store.publish_restart_note(agent, key)?;
            self.inner.bus.emit(
                Actor::user(),
                EventData::MessageSent(message.clone().into()),
            );
            self.inner.bus.emit(
                Actor::user(),
                EventData::MessageDelivered(message.clone().into()),
            );
        }
        Ok(message)
    }

    pub async fn release_restart(
        &self,
        agent: &str,
        key: &str,
        attempt: &str,
    ) -> Result<(), Error> {
        {
            let _delivery = self.inner.delivery.write().await;
            let ordinal = parse_attempt(attempt)?;
            let previous = self
                .store()?
                .restart(agent, key)?
                .ok_or_else(|| Error::conflict("restart not reserved"))?;
            if let Some(done) = previous.released.filter(|done| *done != ENDED) {
                return if done == ordinal {
                    Ok(())
                } else {
                    Err(Error::conflict("restart released to another Attempt"))
                };
            }
            let at = self.restart_binding(agent, key, attempt).await?;
            let mut store = self.store()?;
            store.require_generation(agent, at)?;
            let previous = store
                .restart(agent, key)?
                .ok_or_else(|| Error::conflict("restart not reserved"))?;
            if !matches!(
                previous.prompt,
                FirstPrompt::Absent | FirstPrompt::Published { .. }
            ) {
                return Err(Error::conflict("first prompt not recorded"));
            }
            if let Some(id) = previous.prompt.note()
                && store.bound(id)?.0 > ordinal
            {
                return Err(Error::conflict(
                    "first prompt acknowledgement is newer than release Attempt",
                ));
            }
            store.atomically(|s| s.release_restart(agent, key, at))?;
        }
        nudge(&self.inner, agent).await;
        Ok(())
    }

    async fn restart_binding(
        &self,
        agent: &str,
        key: &str,
        attempt: &str,
    ) -> Result<store::Binding, Error> {
        let attempt = parse_attempt(attempt)?;
        let restart = self
            .store()?
            .restart(agent, key)?
            .ok_or_else(|| Error::conflict("restart not reserved"))?;
        let nodes = load_rail_nodes(&self.inner).await?;
        let node = nodes
            .iter()
            .find(|n| n.id == agent)
            .ok_or_else(|| Error::not_found(agent))?;
        let at = binding(node);
        if at.0 != attempt
            || attempt <= restart.before
            || ended(node)
            || node.status_revision().is_none()
        {
            return Err(Error::conflict("matching restarted Attempt not live"));
        }
        let mut store = self.store()?;
        reconcile(
            &self.inner,
            &mut store,
            agent,
            at,
            Ending {
                end: End::Live,
                receiver: Receiver::Agent,
                restart: false,
            },
        )?;
        store.require_generation(agent, at)?;
        Ok(at)
    }
}

fn parse_attempt(attempt: &str) -> Result<i64, Error> {
    contracts::agent::Ordinal::parse(attempt)
        .map(|n| n.get())
        .ok_or_else(|| Error::invalid_params("invalid Attempt"))
}
