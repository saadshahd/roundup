use super::*;

pub(crate) fn settle(inner: &Inner, agent: &str) {
    if let Err(err) = failure::settle(inner, agent) {
        log_failure("confirm_inbox", &err.to_string());
        inner.work.notify_one();
    }
}

pub(crate) fn confirm_ids(inner: &Inner, agent: &str, ids: &[u32]) -> bool {
    match try_confirm(inner, agent, ids) {
        Ok(repeated) => repeated,
        Err(err) => {
            log_failure("confirm_inbox", &err.to_string());
            owe(inner, agent, ids.iter().copied());
            inner.work.notify_one();
            false
        }
    }
}

fn owe(inner: &Inner, agent: &str, ids: impl IntoIterator<Item = u32>) {
    lock(&inner.owed_confirmations)
        .entry(agent.to_owned())
        .or_default()
        .extend(ids);
}

pub(crate) fn is_owed(inner: &Inner, agent: &str, id: u32) -> bool {
    lock(&inner.owed_confirmations)
        .get(agent)
        .is_some_and(|ids| ids.contains(&id))
}

pub(crate) fn confirm_owed(inner: &Inner) -> bool {
    let owed = std::mem::take(&mut *lock(&inner.owed_confirmations));
    for (agent, ids) in owed {
        let ids: Vec<u32> = ids.into_iter().collect();
        if let Err(err) = try_confirm(inner, &agent, &ids) {
            log_failure("confirm_inbox", &err.to_string());
            owe(inner, &agent, ids);
        }
    }
    lock(&inner.owed_confirmations).is_empty()
}

fn try_confirm(inner: &Inner, agent: &str, ids: &[u32]) -> Result<bool, Error> {
    let (mut messages, repeated) = lock(&inner.store).confirm_flight(agent, ids)?;
    messages.sort_by_key(|m| m.id);
    for message in &messages {
        if message.reply_to.is_some() {
            for dropped in crate::pushes::drop_blocked(inner, &message.from.id, agent) {
                lock(&inner.inbox_written).remove(&dropped.id);
                inner
                    .bus
                    .emit(Actor::daemon(), EventData::MessageDropped(dropped.into()));
            }
        }
    }
    for message in messages {
        lock(&inner.inbox_written).remove(&message.id);
        inner
            .bus
            .emit(Actor::daemon(), EventData::MessageDelivered(message.into()));
    }
    settle(inner, agent);
    Ok(repeated)
}
