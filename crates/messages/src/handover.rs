use agents::{StopRead, StopTurn};
use contracts::message::{StopHandover, StopHandoverParams, TranscriptEnd};

use super::*;

pub(crate) const HANDED: &str = "handed at the turn's end; waiting for the receiver to take it";

const GRACE: std::time::Duration =
    std::time::Duration::from_millis(failure::RECEIPT_GRACE_MS.unsigned_abs());

pub(crate) fn awaits(inner: &Inner, handed: &store::Handed) -> bool {
    let since = lock(&inner.handed).get(&handed.id).copied();
    since.unwrap_or(inner.opened).elapsed() < GRACE
}

async fn acknowledge(inner: &Inner, agent: &str, stop: &Stop) -> Result<(), Error> {
    let earlier: Vec<store::Handed> = lock(&inner.store)
        .handed_to(agent)?
        .into_iter()
        .filter(|handed| {
            handed.attempt == stop.attempt
                && handed.asked_at < stop.asked_at
                && !flight::is_owed(inner, agent, handed.id)
        })
        .collect();
    if earlier.is_empty() {
        return failure::forget_settled(inner);
    }
    let notes = lock(&inner.store).list_pending_to(agent)?;
    let (mut taken, mut left) = (Vec::new(), Vec::new());
    for handed in earlier {
        let continued = handed.turn == stop.read.turn && stop.read.continued;
        if continued || written_down(inner, &notes, &handed).await? {
            taken.push(handed.id);
        } else {
            left.push(handed);
        }
    }
    if !taken.is_empty()
        && let Some(inbox) = inner.inbox.get()
    {
        crate::note_inbox::landed(inner, inbox.as_ref(), agent, &notes, &taken).await;
    }
    for handed in left {
        log::warn!(
            "messages: {agent}: hand-over of {} ended without the Engine's word",
            handed.id
        );
        lock(&inner.store).forget_handed(handed.id)?;
        failure::typing_lost(inner, handed.id);
    }
    failure::forget_settled(inner)
}

async fn written_down(
    inner: &Inner,
    notes: &[Message],
    handed: &store::Handed,
) -> Result<bool, Error> {
    match &handed.transcript {
        Some(end) => submitted::wrote_down(inner, notes, handed.id, end.clone(), false).await,
        None => Ok(false),
    }
}

fn take_back(inner: &Inner, agent: &str, stop: &Stop) -> Result<(), Error> {
    let mut store = lock(&inner.store);
    lock(&inner.failures).hook_gave_up(agent, stop.asked_at);
    for handed in store.handed_to(agent)? {
        if handed.attempt == stop.attempt
            && handed.asked_at == stop.asked_at
            && !lock(&inner.typing).contains(&handed.id)
        {
            store.take_back(handed.id)?;
            failure::hold(inner, &[handed.id], Some(failure::RECEIVER_BUSY));
        }
    }
    Ok(())
}

pub(crate) async fn settle_unanswered(
    inner: &Inner,
    agent: &str,
    attempt: i64,
) -> Result<(), Error> {
    let left: Vec<store::Handed> = lock(&inner.store)
        .handed_to(agent)?
        .into_iter()
        .filter(|handed| handed.attempt != attempt || !awaits(inner, handed))
        .filter(|handed| !flight::is_owed(inner, agent, handed.id))
        .collect();
    if left.is_empty() {
        return Ok(());
    }
    let notes = lock(&inner.store).list_pending_to(agent)?;
    for handed in left {
        let taken = written_down(inner, &notes, &handed).await?;
        if taken && let Some(inbox) = inner.inbox.get() {
            crate::note_inbox::landed(inner, inbox.as_ref(), agent, &notes, &[handed.id]).await;
        } else if handed.attempt != attempt && !lock(&inner.store).hand_again(handed.id)? {
            failure::typing_lost(inner, handed.id);
        }
    }
    Ok(())
}

struct Stop {
    attempt: i64,
    asked_at: i64,
    read: StopTurn,
    transcript: Option<TranscriptEnd>,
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
        let (attempt, asked_at) = (p.attempt.get(), p.asked_at);
        if p.gave_up {
            let Some(read) = agents::stop_turn(&p.payload) else {
                return Ok(StopHandover::default());
            };
            let stop = Stop {
                attempt,
                asked_at,
                read,
                transcript: None,
            };
            acknowledge(inner, &p.id, &stop).await?;
            take_back(inner, &p.id, &stop)?;
            inner.work.notify_one();
            return Ok(StopHandover::default());
        }
        let Some(inbox) = inner.inbox.get() else {
            return Ok(StopHandover::default());
        };
        let StopRead::Turn(read) = inbox.read_stop(&p.id, p.attempt.as_str(), &p.payload).await
        else {
            return Ok(StopHandover::default());
        };
        let stop = Stop {
            attempt,
            asked_at,
            read,
            transcript: p.transcript,
        };
        let _delivery = inner.delivery.write().await;
        acknowledge(inner, &p.id, &stop).await?;
        lock(&inner.store).forget_answered(&p.id, attempt)?;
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
        settle_unanswered(inner, &p.id, attempt).await?;
        submitted::settle_answered(inner, Some((&p.id, attempt))).await?;
        submitted::settle_written_down(inner, &p.id).await?;
        let reason = hand(inner, &p.id, at, &stop).await?;
        Ok(StopHandover {
            answer: reason.map_or_else(
                || serde_json::json!({}),
                |reason| (stop.read.block)(&reason),
            ),
        })
    }
}

async fn hand(
    inner: &Arc<Inner>,
    agent: &str,
    at: store::Binding,
    stop: &Stop,
) -> Result<Option<String>, Error> {
    let notes = crate::note_inbox::load_typed_queue(inner, agent, at, Pick::Fresh).await?;
    if notes.is_empty() {
        return Ok(None);
    }
    let Some((empty_ids, pieces)) = crate::note_inbox::render_typed_batch(inner, &notes).await?
    else {
        return Ok(None);
    };
    let handed: Vec<u32> = pieces.iter().map(|(id, _)| *id).collect();
    {
        let mut store = lock(&inner.store);
        if lock(&inner.failures).hook_has_gone(agent, stop.asked_at)
            || !store.record_handed(
                &handed,
                at.0,
                &stop.read.turn,
                stop.asked_at,
                stop.transcript.as_ref(),
            )?
        {
            return Ok(None);
        }
        let mut since = lock(&inner.handed);
        since.retain(|_, at| at.elapsed() < GRACE);
        since.extend(handed.iter().map(|id| (*id, tokio::time::Instant::now())));
    }
    if !empty_ids.is_empty() {
        confirm_ids(inner, agent, &empty_ids);
    }
    if pieces.is_empty() {
        return Ok(None);
    }
    failure::hold(inner, &handed, Some(HANDED));
    Ok(Some(crate::note_inbox::joined(&pieces)))
}
