use std::collections::{HashMap, HashSet};
use std::time::Duration;

use backon::{BackoffBuilder, ExponentialBuilder};

use super::*;

const SHOWN_AFTER_MISSES: u32 = 4;
pub(crate) const READ_RETRY_MS: i64 = 5_000;
const SHOWN_WRITE_FAILS: u32 = 4;
const DRAFT_QUIET_MS: i64 = 60_000;
pub(crate) const IDLE_UNWRITTEN_AFTER_MS: i64 = 60_000;
const IDLE_RETRY_MS: i64 = 5_000;

pub(crate) const UNREADABLE: &str = "transcript unreadable";
pub(crate) const WRITE_FAILED: &str = "inbox write failed";
pub(crate) const AWAITING_INPUT: &str =
    "held until the user's first input in this Attempt; only the user's input releases it";
pub(crate) const INBOX_NOT_READY: &str = "held until the receiver's inbox is ready";
pub(crate) const RECEIVER_BUSY: &str = "the receiver is busy; written when it is idle";
pub(crate) const BUSY_WORKING: &str = "the receiver is busy (working); written when it is idle";
const BUSY_REASONS: [&str; 5] = [
    RECEIVER_BUSY,
    BUSY_WORKING,
    "the receiver is busy (needs-you); written when it is idle",
    "the receiver is busy (blocked); written when it is idle",
    "the receiver is busy (starting); written when it is idle",
];

pub(crate) fn busy_reason(status: Option<&contracts::Status>) -> &'static str {
    match status.map(|s| (s.kind, s.label.as_str())) {
        Some((contracts::Kind::Working, "starting")) => BUSY_REASONS[4],
        Some((contracts::Kind::Working, _)) => BUSY_REASONS[1],
        Some((contracts::Kind::NeedsYou, _)) => BUSY_REASONS[2],
        Some((contracts::Kind::Blocked, _)) => BUSY_REASONS[3],
        _ => RECEIVER_BUSY,
    }
}

fn is_busy_reason(reason: Option<&str>) -> bool {
    reason.is_some_and(|reason| BUSY_REASONS.contains(&reason))
}

pub(crate) const IDLE_UNWRITTEN: &str =
    "the receiver is idle but this note was not written; retrying";
pub(crate) const RECEIVER_STOPPED: &str = "the receiver is stopped; written once it runs again";
pub(crate) const DRAFT_OPEN: &str = "waiting on your draft in the receiver's Terminal";
pub(crate) const NO_CHANNEL: &str = "no Channel";
pub(crate) const RESTART_RESERVED: &str = "held until the reserved restart ends";
pub(crate) const UNCONFIRMED: &str = "typed once, never confirmed";
pub(crate) const AWAITING_RECEIPT: &str = "typed; waiting for the receiver to start its turn";
pub(crate) const TAKEN_UP_MS: i64 = 30_000;

pub(crate) const RECEIPT_GRACE_MS: i64 = 2 * 60_000;

pub(crate) fn waiting_reason(
    admitted: bool,
    inbox: contracts::agent::Inbox,
) -> Option<&'static str> {
    if !admitted {
        Some(AWAITING_INPUT)
    } else if inbox != contracts::agent::Inbox::Ok {
        Some(INBOX_NOT_READY)
    } else {
        None
    }
}

pub(crate) fn hold(inner: &Inner, ids: &[u32], reason: Option<&'static str>) {
    let mut waiting = lock(&inner.waiting);
    for id in ids {
        match reason {
            Some(reason) => waiting.insert(*id, reason),
            None => waiting.remove(id),
        };
    }
}

pub(crate) fn hold_for(inner: &Inner, ids: &[u32], cause: String) {
    let mut waiting = lock(&inner.waiting);
    for id in ids {
        waiting.insert(*id, cause.clone());
    }
}

pub(crate) fn forget_settled(inner: &Inner) -> Result<(), Error> {
    let mut pending = runtime::IdSet::default();
    pending.extend(lock(&inner.store).pending_all()?.into_iter().map(|m| m.id));
    lock(&inner.waiting).retain(|id| pending.contains(&id));
    lock(&inner.failures)
        .entered
        .retain(|id, _| pending.contains(id));
    Ok(())
}

pub(crate) fn with_waiting(inner: &Inner, mut message: Message) -> Result<Message, Error> {
    if message.status == MessageStatus::Pending {
        message.waiting = lock(&inner.waiting).get(&message.id).map(str::to_owned);
        message.resent = lock(&inner.store).resent(message.id)?;
    }
    Ok(message)
}

pub(crate) struct Typed {
    at: store::Binding,
    since: i64,
    ids: Vec<u32>,
}

pub(crate) struct Failures {
    cause: HashMap<String, &'static str>,
    pub(crate) typed: HashMap<String, Typed>,
    since: HashMap<String, i64>,
    seen: HashSet<String>,
    written: HashSet<String>,
    entered: HashMap<u32, i64>,
    gave_up: HashMap<String, i64>,
    misses: HashMap<String, u32>,
    write_fails: HashMap<String, u32>,
    shown: HashSet<String>,
    pub(crate) jitter: Option<u64>,
}

impl Default for Failures {
    fn default() -> Self {
        Self {
            cause: HashMap::new(),
            typed: HashMap::new(),
            since: HashMap::new(),
            seen: HashSet::new(),
            written: HashSet::new(),
            entered: HashMap::new(),
            gave_up: HashMap::new(),
            misses: HashMap::new(),
            write_fails: HashMap::new(),
            shown: HashSet::new(),
            jitter: (!cfg!(test)).then(|| {
                use std::hash::{BuildHasher, Hasher};
                std::collections::hash_map::RandomState::new()
                    .build_hasher()
                    .finish()
            }),
        }
    }
}

impl Failures {
    pub(crate) fn hook_gave_up(&mut self, agent: &str, asked_at: i64) {
        let last = self.gave_up.entry(agent.to_owned()).or_insert(asked_at);
        *last = asked_at.max(*last);
    }

    pub(crate) fn hook_has_gone(&self, agent: &str, asked_at: i64) -> bool {
        self.gave_up
            .get(agent)
            .is_some_and(|last| *last >= asked_at)
    }

    fn forget(&mut self, agent: &str) {
        self.cause.remove(agent);
        self.typed.remove(agent);
        self.since.remove(agent);
        self.seen.remove(agent);
        self.written.remove(agent);
        self.misses.remove(agent);
        self.write_fails.remove(agent);
        self.shown.remove(agent);
    }

    fn retain_waiting(&mut self, waiting: &[String]) {
        let gone: Vec<String> = (self.cause.keys().chain(self.since.keys()))
            .chain(self.typed.keys())
            .chain(self.seen.iter().chain(self.written.iter()))
            .chain(self.misses.keys())
            .chain(self.write_fails.keys())
            .chain(self.shown.iter())
            .filter(|agent| !waiting.contains(agent))
            .cloned()
            .collect();
        for agent in gone {
            self.forget(&agent);
        }
    }

    fn wait_ms(&self, agent: &str) -> i64 {
        let misses = self.misses.get(agent).copied().unwrap_or(0) as usize;
        let mut schedule = ExponentialBuilder::default()
            .with_min_delay(Duration::from_secs(30))
            .with_factor(2.0)
            .with_max_delay(Duration::from_secs(8 * 60))
            .without_max_times();
        if let Some(seed) = self.jitter {
            schedule = schedule
                .with_jitter()
                .with_jitter_seed(seed ^ misses as u64);
        }
        schedule
            .build()
            .nth(misses)
            .map_or(i64::MAX, |d| d.as_millis() as i64)
    }
}

pub(crate) fn wrote(inner: &Inner, agent: &str) {
    let now = (inner.clock)();
    let mut failures = lock(&inner.failures);
    failures.since.insert(agent.to_owned(), now);
    failures.written.insert(agent.to_owned());
    failures.write_fails.remove(agent);
}

pub(crate) fn write_failed(inner: &Inner, agent: &str) {
    {
        let mut failures = lock(&inner.failures);
        *failures.write_fails.entry(agent.to_owned()).or_insert(0) += 1;
        failures.cause.insert(agent.to_owned(), WRITE_FAILED);
    }
    rail_changed(inner);
}

pub(crate) fn unconfirm(inner: &Inner, agent: &str, at: store::Binding, id: u32) -> bool {
    let held = has_receipt_record(inner, agent, at, id);
    if held {
        hold(inner, &[id], Some(UNCONFIRMED));
        record(inner, agent, UNCONFIRMED);
    }
    held
}

pub(crate) enum Restored {
    Absent,
    Typed,
    Written,
}

pub(crate) fn restore(
    inner: &Inner,
    store: &store::Store,
    agent: &str,
    at: store::Binding,
    id: u32,
    restored: &mut crate::runtime::IdSet,
) -> Result<Restored, Error> {
    if lock(&inner.inbox_written).contains_key(&id) {
        return Ok(Restored::Absent);
    }
    if store.typed_by_hand(id)? {
        if is_lost(inner, id) {
            typed_unreceipted(inner, agent, at, &[id]);
        }
        return Ok(Restored::Typed);
    }
    if !store.written_in_live(agent, id, at)? {
        return Ok(Restored::Absent);
    }
    restored.insert(id);
    lock(&inner.inbox_written).insert(id, at.0);
    wrote(inner, agent);
    Ok(Restored::Written)
}

pub(crate) fn entered(inner: &Inner, ids: &[u32]) {
    let now = (inner.clock)();
    let mut failures = lock(&inner.failures);
    failures.entered.extend(ids.iter().map(|id| (*id, now)));
    drop(failures);
    hold(inner, ids, Some(AWAITING_RECEIPT));
}

pub(crate) fn typing_lost(inner: &Inner, id: u32) {
    lock(&inner.failures).entered.insert(id, i64::MIN);
}

pub(crate) fn owes_enter(inner: &Inner, agent: &str, at: store::Binding, id: u32) -> bool {
    !has_receipt_record(inner, agent, at, id) && !lock(&inner.failures).entered.contains_key(&id)
}

pub(crate) fn is_lost(inner: &Inner, id: u32) -> bool {
    let now = (inner.clock)();
    lock(&inner.failures)
        .entered
        .get(&id)
        .is_some_and(|since| now.saturating_sub(*since) >= TAKEN_UP_MS)
}

pub(crate) async fn admitted(inner: &Inner, agent: &str, message: &Message) -> bool {
    match inner.inbox.get() {
        Some(inbox) => inbox.admits(agent, &message.from).await,
        None => true,
    }
}

pub(crate) fn typed_unreceipted(inner: &Inner, agent: &str, at: store::Binding, ids: &[u32]) {
    let since = (inner.clock)();
    {
        let mut failures = lock(&inner.failures);
        let mut typed = failures
            .typed
            .remove(agent)
            .filter(|typed| typed.at.0 == at.0)
            .map_or_else(Vec::new, |typed| typed.ids);
        typed.extend_from_slice(ids);
        failures.typed.insert(
            agent.to_owned(),
            Typed {
                at,
                since,
                ids: typed,
            },
        );
    }
    hold(inner, ids, Some(AWAITING_RECEIPT));
}

pub(crate) fn awaits_receipt(inner: &Inner, agent: &str, id: u32) -> bool {
    let now = (inner.clock)();
    lock(&inner.failures)
        .typed
        .get(agent)
        .is_some_and(|typed| typed.ids.contains(&id) && now - typed.since < RECEIPT_GRACE_MS)
}

pub(crate) fn may_arrive(inner: &Inner, agent: &str, id: u32) -> bool {
    let unsettled = matches!(
        lock(&inner.failures).cause.get(agent),
        Some(&(UNCONFIRMED | UNREADABLE))
    );
    !unsettled || awaits_receipt(inner, agent, id)
}

pub(crate) fn has_receipt_record(inner: &Inner, agent: &str, at: store::Binding, id: u32) -> bool {
    lock(&inner.failures)
        .typed
        .get(agent)
        .is_some_and(|typed| typed.at.0 == at.0 && typed.ids.contains(&id))
}

pub(crate) fn late_receipt(inner: &Inner, agent: &str, at: store::Binding) -> Vec<u32> {
    let mut failures = lock(&inner.failures);
    match failures.typed.get(agent) {
        Some(typed) if typed.at.0 == at.0 && typed.at.1 < at.1 => failures
            .typed
            .remove(agent)
            .map(|typed| typed.ids)
            .unwrap_or_default(),
        _ => Vec::new(),
    }
}

pub(crate) fn record(inner: &Inner, agent: &str, cause: &'static str) {
    lock(&inner.failures).cause.insert(agent.to_owned(), cause);
}

pub(crate) fn clear(inner: &Inner, agent: &str, cause: &'static str) {
    let mut failures = lock(&inner.failures);
    if failures.cause.get(agent) == Some(&cause) {
        failures.cause.remove(agent);
        if cause == WRITE_FAILED {
            failures.write_fails.remove(agent);
        }
    }
}

pub(crate) fn settle(inner: &Inner, agent: &str) -> Result<(), Error> {
    let waiting = !lock(&inner.store).list_pending_to(agent)?.is_empty();
    if !waiting {
        lock(&inner.failures).forget(agent);
    }
    Ok(())
}

pub(super) async fn sweep(inner: &Arc<Inner>) -> Option<i64> {
    let _busy = rpc::busy::pass("sweep");
    let confirming =
        (!flight::confirm_owed(inner)).then(|| (inner.clock)().saturating_add(READ_RETRY_MS));
    let due = match try_sweep(inner).await {
        Ok(due) => due,
        Err(err) => {
            log_failure("sweep", &err.to_string());
            Some((inner.clock)() + READ_RETRY_MS)
        }
    };
    let sign = sign_pass(inner);
    due.into_iter().chain(sign).chain(confirming).min()
}

pub(crate) fn sign_pass(inner: &Arc<Inner>) -> Option<i64> {
    let messages = Messages {
        inner: Arc::clone(inner),
    };
    let causes = messages.delivery_failures();
    let now = (inner.clock)();
    let mut next: Option<i64> = None;
    let mut shown = HashSet::new();
    for (agent, cause) in &causes {
        if *cause == DRAFT_OPEN
            && let Some(idle) = inner.inbox.get().and_then(|i| i.draft_idle_ms(agent))
            && idle < DRAFT_QUIET_MS
        {
            let at = now.saturating_add(DRAFT_QUIET_MS - idle);
            next = Some(next.map_or(at, |n| n.min(at)));
        }
        if messages.failure_to_show(agent).is_some() {
            shown.insert(agent.clone());
        }
    }
    let moved = std::mem::replace(&mut lock(&inner.failures).shown, shown.clone()) != shown;
    if moved {
        inner
            .bus
            .emit(Actor::daemon(), contracts::EventData::RailChanged);
    }
    next
}

pub(crate) fn watch_keys(inner: &Arc<Inner>, inbox: Arc<dyn NoteInbox>) {
    if inner.inbox.set(Arc::clone(&inbox)).is_err() {
        return;
    }
    let Ok(runtime) = tokio::runtime::Handle::try_current() else {
        return;
    };
    let inner = Arc::downgrade(inner);
    runtime.spawn(async move {
        loop {
            inbox.typed().await;
            let Some(inner) = inner.upgrade() else {
                break;
            };
            keyed(&inner);
        }
    });
}

fn keyed(inner: &Arc<Inner>) {
    let waiting = lock(&inner.failures)
        .cause
        .values()
        .any(|cause| *cause == DRAFT_OPEN);
    if waiting {
        sign_pass(inner);
        inner.work.notify_one();
    }
}

pub(crate) fn rail_changed(inner: &Inner) {
    inner.work.notify_one();
    inner
        .rail_changes
        .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
}

pub(crate) fn saw(
    inner: &Inner,
    event: Result<contracts::Event, tokio::sync::broadcast::error::RecvError>,
) -> Result<contracts::Event, tokio::sync::broadcast::error::RecvError> {
    use contracts::EventData as D;
    let moved = match &event {
        Ok(e) => matches!(
            e.data,
            D::AgentStatus(_)
                | D::AgentChannel(_)
                | D::RailChanged
                | D::RailNodesChanged(_)
                | D::RailRenamed { .. }
        ),
        Err(_) => true,
    };
    if moved {
        rail_changed(inner);
    }
    event
}

fn wait_of(failures: &Failures, agent: &str, stuck: bool) -> i64 {
    if stuck {
        IDLE_RETRY_MS
    } else {
        failures.wait_ms(agent)
    }
}

async fn try_sweep(inner: &Arc<Inner>) -> Result<Option<i64>, Error> {
    let changes = inner.rail_changes.load(std::sync::atomic::Ordering::SeqCst);
    let stamp = lock(&inner.store).pending_stamp()?;
    if *lock(&inner.sweep_quiet) == Some((changes, stamp)) {
        return Ok(None);
    }
    *lock(&inner.sweep_quiet) = None;
    let waiting = lock(&inner.store).pending_receivers()?;
    lock(&inner.failures).retain_waiting(&waiting);
    if waiting.is_empty() {
        return Ok(None);
    }
    let Ok(nodes) = load_rail_nodes(inner).await else {
        for agent in &waiting {
            record(inner, agent, UNREADABLE);
        }
        return Ok(Some((inner.clock)() + READ_RETRY_MS));
    };
    let now = (inner.clock)();
    let mut any_eligible = false;
    let mut next: Option<i64> = None;
    for agent in waiting {
        let pending = lock(&inner.store).list_pending_to(&agent)?;
        let mut parked = true;
        for m in &pending {
            if admitted(inner, &agent, m).await {
                parked = false;
                break;
            }
        }
        let typed = delivery::is_typed(inner, &agent).await;
        let resting = nodes
            .iter()
            .find(|node| node.id == agent && delivery::takes_now(node, typed))
            .filter(|_| !parked);
        let eligible = resting.is_some();
        let left = match resting {
            Some(node) => {
                let at = delivery::binding(node);
                !crate::submitted::left_unsubmitted(inner, &agent, at)
                    .await?
                    .is_empty()
            }
            None => false,
        };
        any_eligible |= eligible;
        let stored = lock(&inner.store)
            .list_pending_to(&agent)?
            .iter()
            .map(|m| m.at)
            .min()
            .unwrap_or(now);
        let oldest = stored;
        let stuck = eligible && now - oldest >= IDLE_UNWRITTEN_AFTER_MS && {
            let waiting = lock(&inner.waiting);
            pending.iter().any(|m| {
                let reason = waiting.get(&m.id).map(AsRef::<str>::as_ref);
                is_busy_reason(reason) || reason == Some(IDLE_UNWRITTEN)
            })
        };
        let due = {
            let mut failures = lock(&inner.failures);
            let seen = !failures.seen.insert(agent.clone());
            if eligible {
                let first_look = !failures.since.contains_key(&agent);
                let since = *failures.since.entry(agent.clone()).or_insert(if seen {
                    now
                } else {
                    stored.min(now)
                });
                if first_look && left || now - since >= wait_of(&failures, &agent, stuck) {
                    failures.since.insert(agent.clone(), now);
                    if failures.written.contains(&agent) {
                        let misses = failures.misses.entry(agent.clone()).or_insert(0);
                        *misses += 1;
                        if *misses >= SHOWN_AFTER_MISSES {
                            failures.cause.entry(agent.clone()).or_insert(UNCONFIRMED);
                        }
                    }
                    true
                } else {
                    false
                }
            } else {
                failures.since.remove(&agent);
                false
            }
        };
        if due {
            delivery::deliver_pending(inner, &agent).await;
        }
        if stuck {
            let ids: Vec<u32> = {
                let waiting = lock(&inner.waiting);
                pending
                    .iter()
                    .map(|m| m.id)
                    .filter(|id| is_busy_reason(waiting.get(id).map(AsRef::<str>::as_ref)))
                    .collect()
            };
            hold(inner, &ids, Some(IDLE_UNWRITTEN));
        } else if eligible {
            let at = oldest.saturating_add(IDLE_UNWRITTEN_AFTER_MS);
            next = Some(next.map_or(at, |n| n.min(at)));
        }
        if eligible {
            let failures = lock(&inner.failures);
            let at = failures.since.get(&agent).map_or(now, |since| {
                since.saturating_add(wait_of(&failures, &agent, stuck))
            });
            next = Some(next.map_or(at, |n| n.min(at)));
        }
    }
    if !any_eligible {
        *lock(&inner.sweep_quiet) = Some((changes, stamp));
    }
    Ok(next)
}

impl Messages {
    pub async fn hold_typed_prompt(
        &self,
        from: &Actor,
        agent: &str,
        text: &str,
    ) -> Result<u32, Error> {
        let node = self
            .resolve_receiver(agent)
            .await?
            .ok_or_else(|| Error::not_found(format!("actor {agent}")))?;
        let at = crate::delivery::binding(&node);
        let id = self
            .store()?
            .hold_typed_prompt(from, agent, text, (self.inner.clock)(), at)?;
        typed_unreceipted(&self.inner, agent, at, &[id]);
        Ok(id)
    }

    pub fn awaits_typed_receipt(&self, agent: &str, id: u32) -> bool {
        awaits_receipt(&self.inner, agent, id)
    }

    pub async fn retry_delivery(&self, agent: &str) -> Option<String> {
        let before = self.held(agent);
        delivery::deliver_pending(&self.inner, agent).await;
        let after = self.held(agent);
        let written = before.iter().any(|(id, reason)| {
            after
                .iter()
                .find(|(held, _)| held == id)
                .is_none_or(|(_, now)| now.as_deref() == Some(AWAITING_RECEIPT) && now != reason)
        });
        if written {
            return None;
        }
        after
            .into_iter()
            .next()
            .map(|(_, reason)| reason.unwrap_or_else(|| "it is still waiting".to_owned()))
    }

    fn held(&self, agent: &str) -> Vec<(u32, Option<String>)> {
        let pending = lock(&self.inner.store).list_pending_to(agent);
        pending
            .unwrap_or_else(|err| {
                log_failure("retry_delivery", &err.to_string());
                Vec::new()
            })
            .into_iter()
            .filter_map(|message| with_waiting(&self.inner, message).ok())
            .map(|message| (message.id, message.waiting))
            .collect()
    }

    pub(super) async fn send_now(
        &self,
        ctx: &Ctx,
        p: contracts::message::MessageId,
    ) -> Result<Message, Error> {
        if ctx.actor.kind != ActorKind::User {
            return Err(Error::forbidden(
                "only the user says their draft is cleared",
            ));
        }
        let message = with_waiting(&self.inner, self.get_or_not_found(p.id)?)?;
        if message.waiting.as_deref() != Some(DRAFT_OPEN) {
            return Err(Error::conflict(format!(
                "message {} is not waiting on your draft",
                p.id
            )));
        }
        if let Some(inbox) = self.inner.inbox.get() {
            inbox.clear_draft(&message.to).await;
        }
        delivery::deliver_pending(&self.inner, &message.to).await;
        ctx.touch(Verb::Wrote, &item(p.id))?;
        with_waiting(&self.inner, self.get_or_not_found(p.id)?)
    }

    pub fn delivery_failures(&self) -> std::collections::HashMap<String, &'static str> {
        lock(&self.inner.failures).cause.clone()
    }

    pub fn shown_failures(&self) -> std::collections::HashMap<String, &'static str> {
        self.delivery_failures()
            .into_keys()
            .filter_map(|agent| Some((self.failure_to_show(&agent)?, agent)))
            .map(|(cause, agent)| (agent, cause))
            .collect()
    }

    pub fn delivery_failure(&self, agent: &str) -> Option<&'static str> {
        lock(&self.inner.failures).cause.get(agent).copied()
    }

    pub fn failure_to_show(&self, agent: &str) -> Option<&'static str> {
        let cause = self.delivery_failure(agent)?;
        let shown = match cause {
            WRITE_FAILED => {
                lock(&self.inner.failures)
                    .write_fails
                    .get(agent)
                    .copied()
                    .unwrap_or(0)
                    >= SHOWN_WRITE_FAILS
            }
            DRAFT_OPEN => self
                .inner
                .inbox
                .get()
                .and_then(|inbox| inbox.draft_idle_ms(agent))
                .is_some_and(|idle| idle >= DRAFT_QUIET_MS),
            _ => true,
        };
        if !shown {
            return None;
        }
        let asks_user = match lock(&self.inner.store).list_pending_to(agent) {
            Ok(pending) => pending.iter().any(|m| m.from.kind != ActorKind::Ext),
            Err(err) => {
                log_failure("failure_to_show", &err.to_string());
                true
            }
        };
        asks_user.then_some(cause)
    }
}

pub(crate) fn drop_stale_fact(
    inner: &Inner,
    store: &store::Store,
    agent: &str,
    note: &Message,
) -> bool {
    if note.from != Actor::daemon()
        || !inner
            .inbox
            .get()
            .is_some_and(|inbox| inbox.fact_is_stale(agent, &note.body))
        || !matches!(
            store.drop_pending(note.id, contracts::message::Reason::Removed),
            Ok(true)
        )
    {
        return false;
    }
    if let Ok(Some(dropped)) = store.get(note.id) {
        inner
            .bus
            .emit(Actor::daemon(), EventData::MessageDropped(dropped.into()));
    }
    true
}
