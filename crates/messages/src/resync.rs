use super::*;
use crate::delivery::{
    End, Ending, Receiver, ending, reconcile_into, reconcile_node_into, reconciled, reopened,
    reopens,
};
use crate::store::{ReceiverState, SeenReceiver};

pub(super) async fn resync(inner: &Arc<Inner>) -> bool {
    match try_resync(inner).await {
        Ok(done) => done,
        Err(err) => {
            log_failure("resync", &err.to_string());
            false
        }
    }
}

async fn try_resync(inner: &Arc<Inner>) -> Result<bool, Error> {
    let open = lock(&inner.store).open_receivers()?;
    let Ok(nodes) = load_rail_nodes(inner).await else {
        return Ok(false);
    };
    let mut events = Vec::new();
    {
        let mut store = lock(&inner.store);
        let ids: Vec<&str> = nodes.iter().map(|node| node.id.as_str()).collect();
        let seen = store.seen_receivers(&ids)?;
        let gone: Vec<_> = open
            .iter()
            .filter(|(id, _)| !seen.contains_key(id))
            .collect();
        let moved: Vec<_> = nodes
            .iter()
            .filter_map(|node| {
                let seen = seen.get(&node.id);
                let renamed = seen.is_none_or(|seen| seen.name.as_ref() != Some(&node.name));
                let settled = seen.is_some_and(|seen| settled(node, seen))
                    && (!node.asleep() || store.slept.get(&node.id) == Some(&binding(node).0));
                (renamed || !settled).then_some((node, renamed, settled))
            })
            .collect();
        if gone.is_empty() && moved.is_empty() {
            return Ok(true);
        }
        store.atomically(|store| {
            for (node, _, _) in moved.iter().filter(|(_, renamed, _)| *renamed) {
                store.record_sender_name(&node.id, &node.name)?;
            }
            for (id, generation) in gone {
                if store.generation(id)? == *generation {
                    end_removed(store, id, *generation, &mut events)?;
                }
            }
            for (node, _, _) in moved.iter().filter(|(_, _, settled)| !settled) {
                reconcile_node_into(store, node, true, &mut events)?;
            }
            Ok(())
        })?;
    }
    emit_all(inner, events);
    Ok(true)
}

fn end_removed(
    store: &mut Store,
    id: &str,
    generation: Option<ReceiverState>,
    events: &mut Vec<EventData>,
) -> Result<(), Error> {
    store.end_restart(id)?;
    store.clear_flights_to(id)?;
    let attempt = generation.map_or(0, |state| state.attempt);
    reconcile_into(
        store,
        id,
        (attempt, i64::MAX),
        Ending {
            end: End::Gone,
            receiver: Receiver::Agent,
            restart: false,
        },
        events,
    )
}

pub(super) fn settled(node: &RailNode, seen: &SeenReceiver) -> bool {
    let Some(state) = seen.state else {
        return false;
    };
    let at = binding(node);
    let ending = ending(node, true);
    let reopens = reopens(node, seen.retiring);
    let from = if reopens { reopened(at) } else { state };
    let pending_moves = if reopens {
        seen.pending_bound
    } else {
        seen.pending && ending.end.closes() && ending.receiver == Receiver::Agent
    };
    from.attempt == at.0
        && !pending_moves
        && reconciled(from, at, ending.end, seen.retiring, seen.reserved) == state
}
