use agents::{StopRead, StopTurn};
use contracts::message::{StopHandover, StopHandoverParams};

use super::*;

pub(crate) const HANDED: &str = "handed at the turn's end; waiting for the receiver to take it";

pub(crate) struct Handed {
    agent: String,
    attempt: i64,
    turn: String,
    since: i64,
    ids: Vec<u32>,
}

pub(crate) fn awaits(inner: &Inner, agent: &str, attempt: i64, id: u32) -> bool {
    let now = (inner.clock)();
    lock(&inner.handed).iter().any(|handed| {
        handed.agent == agent
            && handed.attempt == attempt
            && now - handed.since < failure::RECEIPT_GRACE_MS
            && handed.ids.contains(&id)
    })
}

async fn acknowledge(
    inner: &Inner,
    agent: &str,
    attempt: i64,
    stop: &StopTurn,
) -> Result<(), Error> {
    let taken = {
        let mut handed = lock(&inner.handed);
        handed
            .iter()
            .position(|handed| handed.agent == agent)
            .map(|at| handed.swap_remove(at))
    };
    let Some(handed) = taken else {
        return Ok(());
    };
    if handed.attempt != attempt || handed.turn != stop.turn || !stop.continued {
        log::warn!(
            "messages: {agent}: hand-over of {:?} ended without the Engine's word",
            handed.ids
        );
        return Ok(());
    }
    let notes = {
        let store = lock(&inner.store);
        let mut notes = Vec::with_capacity(handed.ids.len());
        for &id in &handed.ids {
            if let Some(note) = store.record_flight(id, id)? {
                notes.push(note);
            }
        }
        notes
    };
    if let Some(inbox) = inner.inbox.get() {
        crate::note_inbox::landed(inner, inbox.as_ref(), agent, &notes, &handed.ids).await;
    }
    failure::forget_settled(inner)
}

impl Messages {
    pub(super) async fn stop_handover(
        &self,
        ctx: &Ctx,
        p: StopHandoverParams,
    ) -> Result<StopHandover, Error> {
        if !is_receiver(&ctx.actor, &p.id) {
            return Err(Error::forbidden(format!(
                "{} may not take hand-overs for {}",
                ctx.actor.id, p.id
            )));
        }
        let inner = &self.inner;
        let stop = match inner
            .inbox
            .get()
            .map(|inbox| inbox.read_stop(&p.id, p.attempt.as_str(), &p.payload))
        {
            Some(StopRead::Turn(stop)) => stop,
            _ => return Ok(StopHandover::default()),
        };
        let attempt = p.attempt.get();
        let _delivery = inner.delivery.write().await;
        acknowledge(inner, &p.id, attempt, &stop).await?;
        let Some(at) = load_rail_nodes(inner)
            .await
            .ok()
            .and_then(|nodes| nodes.into_iter().find(|node| node.id == p.id))
            .filter(|node| !ended(node))
            .map(|node| binding(&node))
            .filter(|at| at.0 == attempt)
        else {
            return Ok(StopHandover::default());
        };
        let reason = hand(inner, &p.id, at, &stop.turn).await?;
        Ok(StopHandover {
            answer: reason.map_or_else(|| serde_json::json!({}), |reason| (stop.block)(&reason)),
        })
    }
}

async fn hand(
    inner: &Arc<Inner>,
    agent: &str,
    at: store::Binding,
    turn: &str,
) -> Result<Option<String>, Error> {
    let notes = crate::note_inbox::load_typed_queue(inner, agent, at, Pick::Fresh).await?;
    if notes.is_empty() {
        return Ok(None);
    }
    let Some((empty_ids, pieces)) = crate::note_inbox::render_typed_batch(inner, &notes).await?
    else {
        return Ok(None);
    };
    let ids: Vec<u32> = notes.iter().map(|note| note.id).collect();
    if lock(&inner.store).record_flight_all(&ids)?.is_none() {
        return Ok(None);
    }
    if !empty_ids.is_empty() {
        confirm_ids(inner, agent, &empty_ids);
    }
    if pieces.is_empty() {
        return Ok(None);
    }
    let handed: Vec<u32> = pieces.iter().map(|(id, _)| *id).collect();
    failure::hold(inner, &handed, Some(HANDED));
    lock(&inner.handed).push(Handed {
        agent: agent.to_owned(),
        attempt: at.0,
        turn: turn.to_owned(),
        since: (inner.clock)(),
        ids: handed,
    });
    Ok(Some(crate::note_inbox::joined(&pieces)))
}
