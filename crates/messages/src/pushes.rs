use crate::Error;
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::sync::{Arc, Mutex};

use contracts::Actor;
use contracts::agent::DigestEntry;
use contracts::message::{Message, MessageKind, SendParams};
use rpc::Ctx;

use crate::digest::{self, cut, entry_text, push_body};
use crate::store::Store;
use crate::{Inner, Messages, lock, pushes};

pub(crate) const PREFIX: &str = "[digest]";
const WINDOW_MS: i64 = 60_000;
const PUSHES: usize = 8;
const RETRY_MS: i64 = 500;
const OPEN_DIGESTS: usize = 20;
const ROLLUP_CHILDREN: usize = 8;
const ROLLUP_BYTES: usize = 4096;
const MORE_BYTES: usize = 512;

#[derive(Default)]
pub(crate) struct Ledger {
    metas: HashMap<String, Slot>,
    stored: BTreeMap<String, String>,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct Slot {
    #[serde(skip)]
    sent: VecDeque<i64>,
    waiting: Vec<(String, DigestEntry, u32)>,
    #[serde(default)]
    all_quiet: bool,
}

impl Ledger {
    pub(crate) fn load(db: &rusqlite::Connection) -> Self {
        let stored: BTreeMap<String, String> = db
            .prepare("SELECT door, slot FROM push_slots")
            .and_then(|mut stmt| {
                stmt.query_map([], |row| {
                    Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
                })?
                .collect::<rusqlite::Result<_>>()
            })
            .unwrap_or_default();
        let metas = stored
            .iter()
            .filter_map(|(meta, json)| Some((meta.clone(), serde_json::from_str(json).ok()?)))
            .collect();
        Self { metas, stored }
    }

    fn save(&mut self, store: &Mutex<Store>, queued: Option<(&str, &str)>) -> rusqlite::Result<()> {
        let rows = self
            .metas
            .iter()
            .map(|(meta, slot)| {
                let json = serde_json::to_string(slot)
                    .map_err(|err| rusqlite::Error::ToSqlConversionFailure(Box::new(err)))?;
                Ok((meta.clone(), json))
            })
            .collect::<rusqlite::Result<BTreeMap<_, _>>>()?;
        if queued.is_none() && rows == self.stored {
            return Ok(());
        }
        let store = lock(store);
        let tx = store.db.unchecked_transaction()?;
        if let Some((door, child)) = queued {
            tx.execute(
                "DELETE FROM push_intents WHERE door = ?1 AND child = ?2",
                rusqlite::params![door, child],
            )?;
        }
        tx.execute("DELETE FROM push_slots", [])?;
        for (meta, json) in &rows {
            tx.execute(
                "INSERT INTO push_slots (door, slot) VALUES (?1, ?2)",
                rusqlite::params![meta, json],
            )?;
        }
        tx.commit()?;
        self.stored = rows;
        Ok(())
    }

    fn persist(&mut self, store: &Mutex<Store>, queued: Option<(&str, &str)>) {
        if let Err(err) = self.save(store, queued) {
            crate::log_failure("push ledger", &err.to_string());
        }
    }
}

#[cfg(test)]
impl Ledger {
    pub(super) fn waiting_count(&self, meta: &str) -> usize {
        self.metas.get(meta).map_or(0, |slot| slot.waiting.len())
    }
}

impl Slot {
    fn due(&self, now: i64) -> Option<i64> {
        let window_end = self.sent.front().map(|at| at + WINDOW_MS);
        if self.waiting.is_empty() || self.all_quiet || self.sent.len() >= PUSHES {
            window_end
        } else {
            Some(now + RETRY_MS)
        }
    }

    fn expire(&mut self, now: i64) {
        while self.sent.front().is_some_and(|at| *at <= now - WINDOW_MS) {
            self.sent.pop_front();
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) enum Payload {
    #[default]
    Note,
    Digest {
        entries: Vec<DigestEntry>,
        stands_for: u32,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        as_of: Vec<u32>,
    },
    Wake {
        ids: Vec<String>,
    },
}

impl Payload {
    pub(crate) fn is_digest(&self) -> bool {
        matches!(self, Payload::Digest { .. })
    }

    pub(crate) fn weight(&self) -> u32 {
        match self {
            Payload::Digest { stands_for, .. } => *stands_for,
            _ => 1,
        }
    }

    pub(crate) fn entries(&self) -> &[DigestEntry] {
        match self {
            Payload::Digest { entries, .. } => entries,
            _ => &[],
        }
    }

    fn aged(&self, id: u32) -> impl Iterator<Item = (u32, DigestEntry)> + '_ {
        let as_of = match self {
            Payload::Digest { as_of, .. } => as_of.as_slice(),
            _ => &[],
        };
        self.entries()
            .iter()
            .enumerate()
            .map(move |(i, entry)| (as_of.get(i).copied().unwrap_or(id), entry.clone()))
    }

    pub(crate) fn names(&self) -> Vec<String> {
        self.entries().iter().map(|e| e.name.clone()).collect()
    }

    pub(crate) fn is_plain_push(&self, body: &str) -> bool {
        match self {
            Payload::Digest {
                entries,
                stands_for,
                ..
            } => matches!(entries.as_slice(), [entry]
                if body == counted(&digest::push_body(entry), *stands_for)),
            _ => false,
        }
    }
}

#[derive(Default)]
pub(crate) struct Payloads(pub(crate) HashMap<u32, Payload>);

impl Payloads {
    pub(crate) fn of(&self, message: &Message) -> &Payload {
        static NOTE: Payload = Payload::Note;
        self.0.get(&message.id).unwrap_or(&NOTE)
    }
}

pub(crate) fn without(
    body: &str,
    payload: &Payload,
    gone: &std::collections::HashSet<String>,
) -> String {
    let entries = payload.entries();
    if payload.is_plain_push(body) {
        return if entries.iter().any(|e| gone.contains(&e.name)) {
            String::new()
        } else {
            body.to_owned()
        };
    }
    let mut out = String::new();
    let mut at = 0;
    for entry in entries {
        let line = format!("\n{}", digest::entry_text(entry));
        let Some(found) = body[at..].find(&line) else {
            continue;
        };
        let (start, end) = (at + found, at + found + line.len());
        if gone.contains(&entry.name) {
            out.push_str(&body[at..start]);
            at = end;
        } else {
            out.push_str(&body[at..end]);
            at = end;
        }
    }
    out.push_str(&body[at..]);
    out
}

pub(crate) fn bodies_of(found: &[Message], payloads: &Payloads) -> Vec<String> {
    let mut later = std::collections::HashSet::new();
    let mut bodies: Vec<String> = found
        .iter()
        .enumerate()
        .rev()
        .map(|(index, message)| {
            let payload = payloads.of(message);
            if message.kind != MessageKind::Note || !payload.is_digest() {
                return message.body.clone();
            }
            let body = without(&message.body, payload, &later);
            if index
                .checked_sub(1)
                .and_then(|previous| found.get(previous))
                .is_none_or(|previous| {
                    previous.kind != MessageKind::Note
                        || previous.from != message.from
                        || previous.body != message.body
                })
            {
                later.extend(payload.names());
            }
            body
        })
        .collect();
    bodies.reverse();
    bodies
}

pub(crate) fn counted(body: &str, weight: u32) -> String {
    if weight > 1 {
        format!("{body}\n  ({weight} changes)")
    } else {
        body.to_owned()
    }
}

fn compose(header: &str, entries: &[DigestEntry], children: usize) -> (String, Vec<DigestEntry>) {
    let mut rolled: Vec<DigestEntry> = entries.iter().map(digest::rolled).collect();
    let lines: Vec<String> = rolled.iter().map(entry_text).collect();
    let fit = |reserve: usize| {
        let mut used = header.len();
        let mut taken = 0;
        for line in &lines {
            if taken == children || used + 1 + line.len() + reserve > ROLLUP_BYTES {
                break;
            }
            used += 1 + line.len();
            taken += 1;
        }
        taken
    };
    let mut taken = fit(0);
    if taken < lines.len() {
        taken = fit(1 + MORE_BYTES);
    }
    let mut body = header.to_owned();
    for line in lines.iter().take(taken) {
        body.push('\n');
        body.push_str(line);
    }
    if taken < lines.len() {
        let names: Vec<&str> = entries
            .iter()
            .skip(taken)
            .map(|entry| entry.name.as_str())
            .collect();
        let more = format!("[+{} more: {}]", names.len(), names.join(", "));
        body.push('\n');
        body.push_str(&cut(&more, MORE_BYTES));
    }
    rolled.truncate(taken);
    (body, rolled)
}

pub(crate) fn merged(
    (older, older_payload): (&Message, &Payload),
    (newer, newer_payload): (&Message, &Payload),
) -> (String, Payload) {
    let count = older_payload.weight() + newer_payload.weight();
    let header = format!(
        "{PREFIX} [{count} earlier updates: #{} #{}]",
        older.id, newer.id
    );
    let mut aged: Vec<(u32, DigestEntry)> = newer_payload
        .aged(newer.id)
        .chain(older_payload.aged(older.id))
        .collect();
    aged.sort_by_key(|(as_of, _)| std::cmp::Reverse(*as_of));
    let (mut as_of, mut entries): (Vec<u32>, Vec<DigestEntry>) = (Vec::new(), Vec::new());
    for (at, entry) in aged {
        match entries.iter_mut().find(|newest| newest.name == entry.name) {
            Some(newest) => *newest = digest::replaces(newest.clone(), &entry),
            None => {
                as_of.push(at);
                entries.push(entry);
            }
        }
    }
    let (body, entries) = compose(&header, &entries, usize::MAX);
    as_of.truncate(entries.len());
    (
        body,
        Payload::Digest {
            entries,
            stands_for: count,
            as_of,
        },
    )
}

pub(crate) fn rollup_body(waiting: &[(String, DigestEntry, u32)]) -> (String, Payload) {
    let count: u32 = waiting.iter().map(|(_, _, weight)| weight).sum();
    let header = format!("{PREFIX} [{count} updates kept back]");
    let (body, entries) = compose(
        &header,
        &waiting
            .iter()
            .rev()
            .map(|(_, entry, _)| entry.clone())
            .collect::<Vec<_>>(),
        ROLLUP_CHILDREN,
    );
    (
        body,
        Payload::Digest {
            entries,
            stands_for: count,
            as_of: Vec::new(),
        },
    )
}

tokio::task_local! {
    static IN_LEDGER: ();
}

pub(crate) fn carrying_ledger_hold<F: std::future::Future + Send + 'static>(
    work: F,
) -> impl std::future::Future<Output = F::Output> + Send + 'static
where
    F::Output: Send,
{
    let in_ledger = IN_LEDGER.try_with(|()| ()).is_ok();
    async move {
        if in_ledger {
            IN_LEDGER.scope((), work).await
        } else {
            work.await
        }
    }
}

pub(crate) async fn push(
    inner: &Arc<Inner>,
    meta: &str,
    subagent: &str,
    entry: &DigestEntry,
    waking: bool,
) {
    IN_LEDGER
        .scope((), push_locked(inner, meta, subagent, entry, waking))
        .await;
}

async fn push_locked(
    inner: &Arc<Inner>,
    meta: &str,
    subagent: &str,
    entry: &DigestEntry,
    waking: bool,
) {
    let quiet = !waking;
    let _ = crate::trip(inner, "push.queue");
    let mut ledger = inner.pushes.lock().await;
    let now = (inner.clock)();
    let slot = ledger.metas.entry(meta.to_owned()).or_default();
    slot.expire(now);
    let plain = slot.waiting.is_empty() && slot.sent.len() < PUSHES;
    if slot.waiting.is_empty() {
        slot.all_quiet = quiet;
    } else if !quiet {
        slot.all_quiet = false;
    }
    let replaced = slot
        .waiting
        .iter()
        .position(|(id, _, _)| id == subagent)
        .map(|at| slot.waiting.remove(at));
    let (entry, weight) = match replaced {
        Some((_, older, weight)) => (digest::replaces(entry.clone(), &older), weight + 1),
        None => (entry.clone(), 1),
    };
    slot.waiting.push((subagent.to_owned(), entry, weight));
    inner.work.notify_one();
    ledger.persist(&inner.store, Some((meta, subagent)));
    if quiet {
        return;
    }
    let slot = ledger.metas.entry(meta.to_owned()).or_default();
    match crate::load_rail_nodes(inner).await {
        Ok(nodes) => roll_up(inner, meta, slot, now, plain, &nodes).await,
        Err(err) => crate::log_failure("push", &format!("{meta}: {}", err)),
    }
    ledger.persist(&inner.store, Some((meta, subagent)));
}

pub(crate) async fn take_waiting(inner: &Arc<Inner>, door: &str, name: &str) -> u32 {
    let mut ledger = inner.pushes.lock().await;
    let Some(slot) = ledger.metas.get_mut(door) else {
        return 0;
    };
    let mut taken = 0;
    slot.waiting.retain(|(_, entry, weight)| {
        let older = entry.name == name;
        if older {
            taken += weight;
        }
        !older
    });
    if taken > 0 {
        ledger.persist(&inner.store, None);
    }
    taken
}

pub(crate) async fn drop_answered(inner: &Arc<Inner>, reply: &Message) {
    let Some(question) = reply.reply_to else {
        return;
    };
    let child = &reply.to;
    let asked = lock(&inner.store).get(question).ok().flatten();
    if !asked.is_some_and(|asked| {
        asked.kind == MessageKind::Question
            && asked.from.kind == contracts::ActorKind::Agent
            && asked.from.id == *child
    }) {
        return;
    }
    let name = crate::load_rail_nodes(inner)
        .await
        .ok()
        .and_then(|nodes| nodes.into_iter().find(|node| node.id == *child))
        .map(|node| node.base.name);
    let mut ledger = inner.pushes.lock().await;
    let mut changed = false;
    let mut doors: Vec<String> = ledger.metas.keys().cloned().collect();
    for slot in ledger.metas.values_mut() {
        let before = slot.waiting.len();
        slot.waiting
            .retain(|(id, entry, _)| !(id == child && entry.kind == contracts::Kind::Blocked));
        changed |= slot.waiting.len() != before;
    }
    if changed {
        ledger.persist(&inner.store, None);
    }
    drop(ledger);
    doors.push(reply.from.id.clone());
    doors.sort();
    doors.dedup();
    let Some(name) = name else {
        return;
    };
    let store = lock(&inner.store);
    for door in doors {
        let Ok(open) = store.open_digests(&door) else {
            continue;
        };
        for (message, payload) in open {
            let entries = payload.entries();
            let answered = !entries.is_empty()
                && entries
                    .iter()
                    .all(|entry| entry.name == name && entry.kind == contracts::Kind::Blocked);
            if answered && !store.in_flight(message.id).unwrap_or(true) {
                let _ = store.drop_answered(message.id);
            }
        }
    }
}

fn about(entry: &DigestEntry, child: &str) -> bool {
    entry.kind == contracts::Kind::Blocked
        && entry
            .link
            .as_deref()
            .and_then(|link| link.split('?').next())
            .is_some_and(|path| path.rsplit('/').next() == Some(child))
}

pub(crate) fn drop_blocked(inner: &Inner, door: &str, child: &str) -> Vec<Message> {
    if let Ok(mut ledger) = inner.pushes.try_lock()
        && let Some(slot) = ledger.metas.get_mut(door)
    {
        let before = slot.waiting.len();
        slot.waiting
            .retain(|(id, entry, _)| !(id == child && entry.kind == contracts::Kind::Blocked));
        if slot.waiting.len() != before {
            ledger.persist(&inner.store, Some((door, child)));
        }
    }
    let store = lock(&inner.store);
    let Ok(open) = store.open_digests(door) else {
        return Vec::new();
    };
    open.into_iter()
        .filter(|(_, payload)| {
            let entries = payload.entries();
            !entries.is_empty() && entries.iter().all(|entry| about(entry, child))
        })
        .filter_map(|(message, _)| {
            let dropped = matches!(
                store.drop_pending(message.id, contracts::message::Reason::Removed),
                Ok(true)
            );
            dropped
                .then(|| store.get(message.id).ok().flatten())
                .flatten()
        })
        .collect()
}

pub(crate) fn release_quiet<'a>(
    inner: &'a Arc<Inner>,
    door: &'a str,
    turn_start: bool,
) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send + 'a>> {
    Box::pin(release(inner, door, turn_start))
}

async fn release(inner: &Arc<Inner>, door: &str, turn_start: bool) {
    let mut ledger = if IN_LEDGER.try_with(|()| ()).is_ok() {
        let Ok(ledger) = inner.pushes.try_lock() else {
            return;
        };
        ledger
    } else {
        inner.pushes.lock().await
    };
    IN_LEDGER
        .scope((), release_locked(inner, door, turn_start, &mut ledger))
        .await;
}

async fn release_locked(inner: &Arc<Inner>, door: &str, turn_start: bool, ledger: &mut Ledger) {
    let Some(slot) = ledger.metas.get_mut(door) else {
        return;
    };
    if slot.waiting.is_empty() || (turn_start && !slot.all_quiet) {
        return;
    }
    let kept = !turn_start && !slot.all_quiet;
    let pending = lock(&inner.store)
        .list_pending_to(door)
        .is_ok_and(|pending| !pending.is_empty());
    if !kept && turn_start == pending {
        return;
    }
    slot.all_quiet = false;
    let now = (inner.clock)();
    slot.expire(now);
    if kept {
        slot.sent.clear();
    }
    match crate::load_rail_nodes(inner).await {
        Ok(nodes) => roll_up(inner, door, slot, now, false, &nodes).await,
        Err(err) => crate::log_failure("push", &format!("{door}: {err}")),
    }
    ledger.persist(&inner.store, None);
}

pub(crate) fn catch_up<'a>(
    inner: &'a Arc<Inner>,
    door: &'a str,
) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send + 'a>> {
    Box::pin(fold_pending(inner, door))
}

async fn fold_pending(inner: &Arc<Inner>, door: &str) {
    let is_door = crate::load_rail_nodes(inner).await.is_ok_and(|nodes| {
        nodes
            .iter()
            .any(|node| node.id == door && node.kind() == contracts::agent::NodeKind::Workstream)
    });
    if !is_door {
        return;
    }
    let messages = Messages {
        inner: Arc::clone(inner),
    };
    let ctx = Ctx {
        actor: Actor::daemon(),
        bus: inner.bus.clone(),
        touches: Arc::clone(&inner.touches),
    };
    let params = SendParams {
        to: door.to_owned(),
        kind: MessageKind::Note,
        body: PREFIX.to_owned(),
        reply_to: None,
        urgent: None,
    };
    loop {
        let foldable = {
            let store = lock(&inner.store);
            store.open_digests(door).map(|open| {
                open.len() > 1
                    && !open
                        .iter()
                        .any(|(m, _)| store.in_flight(m.id).unwrap_or(true))
            })
        };
        match foldable {
            Ok(true) => {}
            Ok(false) => return,
            Err(err) => return crate::log_failure("catch-up", &err.to_string()),
        }
        let empty = Payload::Digest {
            entries: Vec::new(),
            stands_for: 1,
            as_of: Vec::new(),
        };
        if let Err(err) = messages
            .send_message(&ctx, params.clone(), true, empty)
            .await
        {
            return crate::log_failure("catch-up", &err.to_string());
        }
    }
}

pub(crate) async fn flush(inner: &Arc<Inner>) -> Option<i64> {
    let _busy = rpc::busy::pass("push_flush");
    IN_LEDGER.scope((), flush_locked(inner)).await
}

async fn flush_locked(inner: &Arc<Inner>) -> Option<i64> {
    let now = (inner.clock)();
    let wanted = {
        let mut ledger = inner.pushes.lock().await;
        for slot in ledger.metas.values_mut() {
            slot.expire(now);
        }
        ledger
            .metas
            .values()
            .any(|slot| !slot.waiting.is_empty() && !slot.all_quiet)
    };
    let mut sends = Vec::new();
    if wanted {
        match crate::load_rail_nodes(inner).await {
            Ok(nodes) => {
                let mut ledger = inner.pushes.lock().await;
                for (meta, slot) in &mut ledger.metas {
                    if slot.waiting.is_empty() || slot.all_quiet {
                        continue;
                    }
                    if let Some(sent) = plan(meta, slot, false, &nodes) {
                        let taken = std::mem::take(&mut slot.waiting);
                        slot.sent.push_back(now);
                        slot.all_quiet = false;
                        sends.push((meta.clone(), sent, taken));
                    }
                }
            }
            Err(err) => crate::log_failure("push", &err.to_string()),
        }
    }
    for (meta, sent, taken) in sends {
        if let Err(err) = send_digest(inner, &meta, sent).await {
            crate::log_failure("push", &format!("{meta}: {}", err));
            let mut ledger = inner.pushes.lock().await;
            let slot = ledger.metas.entry(meta).or_default();
            slot.sent.pop_back();
            let newer = std::mem::replace(&mut slot.waiting, taken);
            for (id, entry, weight) in newer {
                match slot.waiting.iter_mut().find(|(queued, _, _)| *queued == id) {
                    Some(queued) => {
                        queued.1 = digest::replaces(entry, &queued.1);
                        queued.2 += weight;
                    }
                    None => slot.waiting.push((id, entry, weight)),
                }
            }
        }
    }
    let mut ledger = inner.pushes.lock().await;
    ledger
        .metas
        .retain(|_, slot| !slot.sent.is_empty() || !slot.waiting.is_empty());
    ledger.persist(&inner.store, None);
    ledger.metas.values().filter_map(|slot| slot.due(now)).min()
}

fn plan(
    meta: &str,
    slot: &mut Slot,
    plain: bool,
    nodes: &[contracts::agent::RailNode],
) -> Option<(String, Payload)> {
    let Some(door) = nodes.iter().find(|node| node.id == meta) else {
        slot.waiting.clear();
        return None;
    };
    slot.waiting
        .retain(|(child, _, _)| nodes.iter().any(|node| node.id == *child));
    if door.terminal_id().is_none()
        || crate::ended(door)
        || slot.waiting.is_empty()
        || slot.sent.len() >= PUSHES
    {
        return None;
    }
    Some(match slot.waiting.as_slice() {
        [(_, entry, 1)] if plain => (
            push_body(entry),
            Payload::Digest {
                entries: vec![entry.clone()],
                stands_for: 1,
                as_of: Vec::new(),
            },
        ),
        waiting => rollup_body(waiting),
    })
}

async fn roll_up(
    inner: &Arc<Inner>,
    meta: &str,
    slot: &mut Slot,
    now: i64,
    plain: bool,
    nodes: &[contracts::agent::RailNode],
) {
    let Some(sent) = plan(meta, slot, plain, nodes) else {
        return;
    };
    match send_digest(inner, meta, sent).await {
        Ok(()) => {
            slot.sent.push_back(now);
            slot.waiting.clear();
            slot.all_quiet = false;
        }
        Err(err) => crate::log_failure("push", &format!("{meta}: {}", err)),
    }
}

async fn send_digest(
    inner: &Arc<Inner>,
    meta: &str,
    (body, payload): (String, Payload),
) -> Result<(), Error> {
    let messages = Messages {
        inner: Arc::clone(inner),
    };
    let ctx = Ctx {
        actor: Actor::daemon(),
        bus: inner.bus.clone(),
        touches: Arc::clone(&inner.touches),
    };
    let params = |body: String| SendParams {
        to: meta.to_owned(),
        kind: MessageKind::Note,
        body,
        reply_to: None,
        urgent: None,
    };
    crate::trip(inner, "push")?;
    messages
        .send_message(&ctx, params(body), false, payload)
        .await?;
    while lock(&inner.store).open_digests(meta)?.len() > OPEN_DIGESTS {
        if let Err(err) = messages
            .send_message(
                &ctx,
                params(PREFIX.to_owned()),
                true,
                Payload::Digest {
                    entries: Vec::new(),
                    stands_for: 1,
                    as_of: Vec::new(),
                },
            )
            .await
        {
            crate::log_failure("push", &err.to_string());
            break;
        }
    }
    Ok(())
}

pub(crate) async fn waiting_counts(
    inner: &Arc<Inner>,
    with_quiet: bool,
) -> Result<HashMap<String, u32>, Error> {
    let ledger = inner.pushes.lock().await;
    let store = lock(&inner.store);
    let mut counts = store.door_waiting(with_quiet)?;
    for (door, slot) in &ledger.metas {
        if slot.all_quiet && !with_quiet {
            continue;
        }
        if slot.waiting.is_empty() {
            continue;
        }
        let digested: Vec<DigestEntry> = store
            .open_digests(door)?
            .into_iter()
            .flat_map(|(_, payload)| payload.entries().to_vec())
            .collect();
        for (_, entry, weight) in &slot.waiting {
            if !digested.contains(entry) {
                *counts.entry(door.clone()).or_default() += weight;
            }
        }
    }
    Ok(counts)
}

pub(crate) fn is_passive(message: &Message) -> bool {
    message.kind == MessageKind::Note
        && message.from == Actor::daemon()
        && ["[settled]", "[stopped]", "[compacted]"]
            .iter()
            .any(|tag| message.body.starts_with(tag))
}

fn deferred_digests_in(
    store: &crate::store::Store,
    pending: &[Message],
    payloads: &Payloads,
) -> Result<HashSet<u32>, Error> {
    let mut deferred = HashSet::new();
    for message in pending {
        if (payloads.of(message).is_digest() || is_passive(message))
            && !store.in_flight(message.id)?
        {
            deferred.insert(message.id);
        }
    }
    Ok(deferred)
}

impl Messages {
    pub async fn push_digest(
        &self,
        meta: &str,
        subagent: &str,
        entry: &contracts::agent::DigestEntry,
        waking: bool,
    ) {
        pushes::push(&self.inner, meta, subagent, entry, waking).await
    }

    async fn push_checked(&self, mut push: crate::digest::Push) {
        if push.kept_back() {
            let waited = self.wakes().unwrap_or_default().iter().any(|wake| {
                wake.waiter == push.meta && wake.ids.iter().any(|id| id == push.subagent())
            });
            if waited {
                push.waking = true;
            } else {
                let now = (self.inner.clock)();
                lock(&self.inner.kept_back).hold(&push.meta, push.subagent(), now);
            }
        }
        self.push_digest(&push.meta, push.subagent(), &push.entry, push.waking)
            .await;
    }

    pub fn door_acted(&self, door: &str, method: &str, params: &serde_json::Value) {
        let now = (self.inner.clock)();
        lock(&self.inner.kept_back).act(door, method, params, now);
    }

    pub async fn push_changes_state(
        &self,
        seen: &crate::digest::Seen,
        state: &crate::digest::DigestState,
    ) {
        let _one = self.inner.comparing.lock().await;
        for push in seen.changed_state(state) {
            self.push_checked(push).await;
        }
    }

    pub async fn push_changes_for(
        &self,
        seen: &crate::digest::Seen,
        state: &crate::digest::DigestState,
        children: &[&str],
        removed: &[(String, String)],
    ) {
        if children.is_empty() && removed.is_empty() {
            return;
        }
        let _one = self.inner.comparing.lock().await;
        for push in seen.changed_for(state, children, removed) {
            self.push_checked(push).await;
        }
    }

    pub async fn waiting_count_unquiet(&self, door: &str) -> Result<u32, Error> {
        let ledger = self.inner.pushes.lock().await;
        let store = lock(&self.inner.store);
        let mut count = store.door_waiting_one(door, false)?;
        if let Some(slot) = ledger.metas.get(door)
            && !slot.all_quiet
            && !slot.waiting.is_empty()
        {
            let digested: Vec<DigestEntry> = store
                .open_digests(door)?
                .into_iter()
                .flat_map(|(_, payload)| payload.entries().to_vec())
                .collect();
            for (_, entry, weight) in &slot.waiting {
                if !digested.contains(entry) {
                    count += weight;
                }
            }
        }
        Ok(count)
    }

    pub async fn has_non_deferred_pending(&self, ids: &[&str]) -> Result<bool, Error> {
        let store = lock(&self.inner.store);
        for &id in ids {
            let pending = store.list_pending_to(id)?;
            if pending.is_empty() {
                continue;
            }
            let payloads = store.payloads(&pending)?;
            let deferred = deferred_digests_in(&store, &pending, &payloads)?;
            if pending.iter().any(|m| !deferred.contains(&m.id)) {
                return Ok(true);
            }
        }
        Ok(false)
    }

    pub async fn waiting_counts(&self) -> Result<HashMap<String, u32>, Error> {
        waiting_counts(&self.inner, true).await
    }

    #[cfg(test)]
    pub(crate) async fn waiting_counts_unquiet(&self) -> Result<HashMap<String, u32>, Error> {
        waiting_counts(&self.inner, false).await
    }
}

#[cfg(test)]
mod tests;
