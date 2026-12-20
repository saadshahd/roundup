use super::*;

pub(crate) fn settle(inner: &Inner, agent: &str) {
    if let Err(err) = failure::settle(inner, agent) {
        log_failure("confirm_inbox", &err.to_string());
    }
}

pub(crate) fn confirm_ids(inner: &Inner, agent: &str, ids: &[u32]) -> bool {
    let ids = ids.to_vec();
    let confirmed = lock(&inner.store).confirm_flight(agent, &ids);
    match confirmed {
        Ok((mut messages, repeated)) => {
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
            repeated
        }
        Err(err) => {
            log_failure("confirm_inbox", &err.to_string());
            false
        }
    }
}
