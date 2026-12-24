use std::sync::Arc;

use super::{Inner, Messages, failure, lock};

pub(super) fn ahead(inner: &Arc<Inner>, agent: &str, id: u32) -> bool {
    let behind = lock(&inner.first_orders)
        .get(agent)
        .is_some_and(|order| *order != id);
    if behind {
        failure::hold(inner, &[id], Some(failure::FIRST_ORDER_AHEAD));
    }
    behind
}

pub(super) fn take_rewrite(inner: &Arc<Inner>, id: u32) -> bool {
    lock(&inner.rewrites).remove(&id)
}

impl Messages {
    pub fn hold_for_first_order(&self, agent: &str, id: u32) {
        lock(&self.inner.first_orders).insert(agent.to_owned(), id);
    }

    pub async fn release_first_order(&self, agent: &str) {
        if lock(&self.inner.first_orders).remove(agent).is_some() {
            crate::delivery::deliver_pending(&self.inner, agent).await;
        }
    }

    pub async fn write_again(&self, agent: &str, id: u32) -> bool {
        lock(&self.inner.rewrites).insert(id);
        if let Err(err) = crate::delivery::rewrite_note(&self.inner, agent).await {
            log::warn!("messages: the first note of {agent} was not written again: {err}");
        }
        !lock(&self.inner.rewrites).remove(&id)
    }
}
