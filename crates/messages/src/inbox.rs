use contracts::agent::Inbox;

use crate::plan::{self, Batch, Plan};

use super::*;

pub(crate) const REPEAT: &str = "same text as your last Message; Claude Code drops repeats";

pub(crate) async fn is_inbox_send(inner: &Inner, p: &SendParams) -> bool {
    if p.to == Actor::user().id {
        return false;
    }
    match inner.inbox.get() {
        Some(inbox) => inbox.has_inbox(&p.to).await,
        None => true,
    }
}

pub(crate) async fn refuse_mismatch(inner: &Arc<Inner>, note: &Message) -> Result<(), Error> {
    let Some(inbox) = inner.inbox.get() else {
        return Ok(());
    };
    if inbox.check(&note.to).await != Inbox::Mismatch {
        return Ok(());
    }
    Err(Error::inbox_unavailable(
        "Message pending: Claude Code changed its message format",
    ))
}

fn open_job_snapshot(inner: &Arc<Inner>, agent: &str, at: store::Binding) -> Option<String> {
    let inbox = inner.inbox.get()?;
    if lock(&inner.snapshotted).contains(&(agent.to_owned(), at.0)) {
        return None;
    }
    let attempts = |id: &str| -> Result<Vec<String>, Error> {
        let store = lock(&inner.store);
        let mut rows = store
            .db
            .prepare("SELECT record FROM message_results WHERE agent=? ORDER BY seq")
            .map_err(Error::internal)?;
        let records = rows
            .query_map([id], |r| r.get::<_, String>(0))
            .map_err(Error::internal)?;
        let mut attempts = Vec::new();
        for record in records {
            let report: contracts::message::ResultReport =
                serde_json::from_str(&record.map_err(Error::internal)?).map_err(Error::internal)?;
            attempts.push(report.attempt);
        }
        Ok(attempts)
    };
    let reported = |id: &str| attempts(id).map_err(RpcError::from);
    let jobs: Vec<_> = inbox
        .open_jobs(agent, &reported)
        .into_iter()
        .filter(|(id, ..)| inbox.in_reach(agent, id))
        .collect();
    let lost = inbox.lost_children(agent);
    snapshot_sections(jobs, lost)
}

fn snapshot_sections(
    jobs: Vec<(String, String, String)>,
    lost: Vec<(String, String, String)>,
) -> Option<String> {
    let mut sections = Vec::new();
    if !jobs.is_empty() {
        let lines: Vec<String> = jobs
            .into_iter()
            .map(|(id, name, attempt)| format!("- {id} {name} (attempt {attempt})"))
            .collect();
        sections.push(format!("[open jobs]\n{}", lines.join("\n")));
    }
    if !lost.is_empty() {
        let lines: Vec<String> = lost
            .into_iter()
            .map(|(id, name, path)| format!("- {id} {name}: Worktree {path}; Resume is offered"))
            .collect();
        sections.push(format!(
            "[restart: programs not reattached]\n{}",
            lines.join("\n")
        ));
    }
    (!sections.is_empty()).then(|| sections.join("\n\n"))
}

enum Committed {
    Stale,
    Written,
    WriteFailed,
}

pub(crate) async fn send(
    inner: &Arc<Inner>,
    agent: &str,
    at: store::Binding,
    pick: Pick,
    notes: Vec<Message>,
    state: Inbox,
) -> Result<Plan, Error> {
    failure::forget_settled(inner)?;
    crate::submitted::submit_left(inner, agent, at).await?;
    let (batch, session) = match load(inner, agent, at, pick, notes, state).await? {
        Ok(loaded) => loaded,
        Err(plan) => return Ok(plan),
    };
    let plan = plan::plan(&batch);
    match &plan {
        Plan::Stale => {}
        Plan::Hold { ids, why } => failure::hold(inner, ids, *why),
        Plan::Write { .. } => {
            if let Committed::Stale = commit(inner, &batch, &session, &plan).await? {
                return Ok(Plan::Stale);
            }
        }
    }
    Ok(plan)
}

async fn load<'a>(
    inner: &'a Arc<Inner>,
    agent: &'a str,
    at: store::Binding,
    pick: Pick,
    notes: Vec<Message>,
    state: Inbox,
) -> Result<Result<(Batch<'a>, String), Plan>, Error> {
    let asked: Vec<u32> = notes.iter().map(|m| m.id).collect();
    let (mut rewrite, mut restored) = <(crate::runtime::IdSet, crate::runtime::IdSet)>::default();
    let mut admits = std::collections::HashMap::new();
    for m in &notes {
        admits.insert(m.id, failure::admitted(inner, agent, m).await);
    }
    let notes = {
        let store = lock(&inner.store);
        let mut keep = Vec::with_capacity(notes.len());
        for m in notes {
            let written = lock(&inner.inbox_written).get(&m.id).copied();
            if written.is_some_and(|attempt| attempt != at.0) {
                rewrite.insert(m.id);
            }
            if store.in_flight(m.id)? {
                if written == Some(at.0) || failure::awaits_receipt(inner, agent, m.id) {
                    continue;
                }
                if failure::unconfirm(inner, agent, at, m.id) {
                    continue;
                }
                match failure::restore(inner, &store, agent, at, m.id, &mut restored)? {
                    failure::Restored::Absent => {}
                    failure::Restored::Typed => continue,
                    failure::Restored::Written => {
                        keep.push(m);
                        continue;
                    }
                }
            }
            if failure::drop_stale_fact(inner, &store, agent, &m) {
                continue;
            }
            let waiting =
                failure::waiting_reason(admits.get(&m.id).copied().unwrap_or(false), state);
            failure::hold(inner, &[m.id], waiting);
            if waiting.is_none() {
                keep.push(m);
            }
        }
        keep
    };
    let deferred = |why| Plan::Hold {
        ids: asked.clone(),
        why,
    };
    if notes.is_empty() {
        return Ok(Err(deferred(None)));
    }
    let senders: std::collections::HashSet<&str> = notes
        .iter()
        .filter(|m| m.from.kind == ActorKind::Agent)
        .map(|m| m.from.id.as_str())
        .collect();
    if !senders.is_empty() && observe_rail_nodes(inner).await.is_err() {
        return Ok(Err(Plan::Stale));
    }
    let names = {
        let store = lock(&inner.store);
        let names: Result<std::collections::HashMap<String, String>, _> = senders
            .into_iter()
            .map(|id| store.sender_name(id).map(|name| (id.to_owned(), name)))
            .collect();
        let Ok(names) = names else {
            return Ok(Err(Plan::Stale));
        };
        names
    };
    let last = {
        let store = lock(&inner.store);
        let pending = store.pending_all()?;
        pending.iter().all(|m| {
            m.to != agent
                || store.payload(m.id).is_ok_and(|payload| payload.is_digest())
                || notes.iter().any(|n| n.id == m.id)
                || store.in_flight(m.id).unwrap_or(false)
        })
    };
    let snapshot = if last {
        open_job_snapshot(inner, agent, at)
    } else {
        None
    };
    let Some(inbox) = inner.inbox.get() else {
        return Ok(Err(deferred(None)));
    };
    let session = inbox
        .session(agent)
        .await
        .unwrap_or_else(|| format!("attempt:{}", at.0));
    let recorded = lock(&inner.store).last_inbox(agent, &session, at.0)?;
    let previous = if let Some(previous) = recorded {
        previous
    } else {
        let previous = match inbox.previous(agent).await {
            Ok(previous) => previous,
            Err(_) => {
                failure::record(inner, agent, failure::UNREADABLE);
                let ids: Vec<u32> = notes.iter().map(|m| m.id).collect();
                failure::hold(inner, &ids, Some(failure::UNREADABLE));
                return Ok(Err(deferred(Some(failure::UNREADABLE))));
            }
        };
        if let Some(content) = &previous {
            lock(&inner.store).record_inbox(agent, &session, at.0, content)?;
        }
        previous
    };
    let payloads = lock(&inner.store).payloads(&notes)?;
    let quiet = {
        let store = lock(&inner.store);
        let given = if notes.iter().any(|m| payloads.of(m).is_digest()) {
            store.delivered_to(agent)?
        } else {
            Vec::new()
        };
        let history = store.payloads(&given)?;
        receiver_view::are_quiet_digests((&given, &history), (&notes, &payloads))
    };
    let (generation_ok, bounds) = {
        let store = lock(&inner.store);
        let bounds = notes
            .iter()
            .map(|m| store.bound(m.id))
            .collect::<Result<Vec<_>, _>>()?;
        (store.require_generation(agent, at).is_ok(), bounds)
    };
    let batch = Batch {
        agent,
        at,
        pick,
        notes,
        payloads,
        bounds,
        generation_ok,
        names,
        previous,
        rewrite,
        restored,
        quiet,
        snapshot,
        render: inbox.renderer(agent).await,
    };
    Ok(Ok((batch, session)))
}

async fn commit(
    inner: &Arc<Inner>,
    batch: &Batch<'_>,
    session: &str,
    plan: &Plan,
) -> Result<Committed, Error> {
    let Plan::Write {
        said,
        repeats,
        empty,
        snapshot: attached,
    } = plan
    else {
        return Ok(Committed::Written);
    };
    let (agent, at) = (batch.agent, batch.at);
    let notes: Vec<&Message> = batch
        .notes
        .iter()
        .filter(|m| {
            repeats.contains(&m.id)
                || said.iter().any(|e| e.id == m.id)
                || empty.iter().any(|e| e.id == m.id)
        })
        .collect();
    let ids: Vec<u32> = notes.iter().map(|m| m.id).collect();
    failure::hold(inner, &ids, None);
    let _typing = {
        let mut store = lock(&inner.store);
        let bounds = ids
            .iter()
            .map(|id| store.bound(*id))
            .collect::<Result<Vec<_>, _>>()?;
        if plan::is_stale(
            at,
            batch.pick,
            store.require_generation(agent, at).is_ok(),
            &bounds,
        ) {
            return Ok(Committed::Stale);
        }
        {
            let mut typing = lock(&inner.typing);
            if ids.iter().any(|id| typing.contains(id)) {
                return Ok(Committed::Stale);
            }
            typing.extend(ids.iter().copied());
        }
        let guard = Typing {
            set: &inner.typing,
            ids: ids.clone(),
        };
        if store.record_flight_all(&ids)?.is_none() {
            return Ok(Committed::Stale);
        }
        guard
    };
    let written = match inner.inbox.get() {
        Some(inbox) if !said.is_empty() => inbox.write(agent, said).await,
        _ => Ok(()),
    };
    if written.is_ok() && !said.is_empty() {
        failure::wrote(inner, agent);
    }
    if written.is_ok() && *attached && !said.is_empty() {
        lock(&inner.snapshotted).insert((agent.to_owned(), at.0));
    }
    if written.is_err() {
        failure::write_failed(inner, agent);
        lock(&inner.store)
            .db
            .execute(
                "DELETE FROM message_inbox_last WHERE receiver=? AND session=?",
                rusqlite::params![agent, session],
            )
            .map_err(Error::internal)?;
        for id in &ids {
            lock(&inner.store).clear_flight(*id)?;
        }
        return Ok(Committed::WriteFailed);
    }
    let repeated = {
        let mut store = lock(&inner.store);
        if !said.is_empty() {
            if let Some(last) = said.last() {
                let previous =
                    (batch.render)(last).map_err(|_| Error::internal("inbox content"))?;
                store.record_inbox(agent, session, at.0, &previous)?;
            }
            for entry in said {
                if store.in_flight(entry.id)? {
                    lock(&inner.inbox_written).insert(entry.id, at.0);
                }
            }
        }
        repeats
            .iter()
            .filter_map(|id| store.deliver_repeat(*id).transpose())
            .collect::<Result<Vec<_>, _>>()?
    };
    if !repeated.is_empty() {
        flight::settle(inner, agent);
        for message in repeated {
            inner
                .bus
                .emit(Actor::daemon(), EventData::MessageDelivered(message.into()));
        }
    }
    if let Some(inbox) = inner.inbox.get() {
        for note in &notes {
            if said.iter().any(|entry| entry.id == note.id) {
                inbox.submitted(agent, &note.from).await;
                if note.from.kind == ActorKind::User {
                    failure::rail_changed(inner);
                }
            }
        }
    }
    if !empty.is_empty() {
        let empty: Vec<u32> = empty.iter().map(|entry| entry.id).collect();
        confirm_ids(inner, agent, &empty);
    }
    Ok(Committed::Written)
}

impl Messages {
    pub fn set_inbox(&self, inbox: Arc<dyn NoteInbox>) {
        failure::watch_keys(&self.inner, inbox);
    }

    pub fn confirm_inbox(&self, agent: &str, ids: &[u32]) {
        confirm_ids(&self.inner, agent, ids);
    }
}

struct Typing<'a> {
    set: &'a Mutex<crate::runtime::IdSet>,
    ids: Vec<u32>,
}

impl Drop for Typing<'_> {
    fn drop(&mut self) {
        let mut set = lock(self.set);
        for id in &self.ids {
            set.remove(id);
        }
    }
}

#[cfg(test)]
pub(crate) mod tests;
