use crate::Error;
use contracts::agent::DigestEntry;
use contracts::message::{MessageKind, SendParams};
use contracts::{Actor, Kind};
use rpc::Ctx;

use crate::digest::{cut, kind_word};
use crate::pushes::Payload;
use crate::{Messages, lock};

pub(crate) const PREFIX: &str = "[wake]";
pub const DEFAULT_WITHIN_MIN: u32 = 60;
pub const MIN_WITHIN_MIN: u32 = 1;
pub const MAX_WITHIN_MIN: u32 = 1440;
const MINUTE_MS: i64 = 60_000;
const ENTRY_BYTES: usize = 512;
const OPEN_REQUESTS: u32 = 8;
const GONE: &str = "wait already ended";

#[derive(Clone, Copy)]
pub(crate) enum Ending {
    Wake(u32),
    Ask(u32),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Wake {
    pub id: u32,
    pub waiter: String,
    pub ids: Vec<String>,
    pub any_of: bool,
    pub finished: Vec<String>,
    pub seen: u64,
    pub due_at: Option<i64>,
    pub created_at: i64,
}

impl Wake {
    #[must_use]
    pub fn holds(&self) -> bool {
        if self.any_of {
            !self.finished.is_empty()
        } else {
            self.ids.iter().all(|id| self.finished.contains(id))
        }
    }
}

#[must_use]
pub fn finished(kind: Kind) -> bool {
    matches!(kind, Kind::Idle | Kind::Done | Kind::Error | Kind::NeedsYou)
}

#[must_use]
pub fn note_body(entries: &[DigestEntry]) -> String {
    let line = |text: &str| text.replace(['\n', '\r'], " ");
    let mut body = PREFIX.to_owned();
    for entry in entries {
        let text = format!(
            "{} is {}\n  last: {}",
            line(&entry.name),
            kind_word(entry.kind),
            line(&entry.last)
        );
        body.push('\n');
        body.push_str(&cut(&text, ENTRY_BYTES));
    }
    body
}

#[must_use]
pub fn deadline_body(entries: &[(DigestEntry, u64)]) -> String {
    let line = |text: &str| text.replace(['\n', '\r'], " ");
    let mut body = format!("{PREFIX} deadline");
    for (entry, minutes) in entries {
        let text = format!(
            "{} is {}\n  held: {}m\n  last: {}",
            line(&entry.name),
            kind_word(entry.kind),
            minutes,
            line(&entry.last)
        );
        body.push('\n');
        body.push_str(&cut(&text, ENTRY_BYTES));
    }
    body
}

impl Messages {
    #[must_use]
    pub fn now_ms(&self) -> i64 {
        (self.inner.clock)()
    }

    pub fn save_wake(
        &self,
        waiter: &str,
        ids: &[String],
        any_of: bool,
        finished: &[String],
        seen: u64,
        within: Option<u32>,
    ) -> Result<Wake, Error> {
        let minutes = within.unwrap_or(DEFAULT_WITHIN_MIN);
        if !(MIN_WITHIN_MIN..=MAX_WITHIN_MIN).contains(&minutes) {
            return Err(Error::invalid_params(format!(
                "within must be {MIN_WITHIN_MIN} to {MAX_WITHIN_MIN} minutes"
            )));
        }
        let due_at = (self.inner.clock)().saturating_add(i64::from(minutes) * MINUTE_MS);
        let store = lock(&self.inner.store);
        let wake = Wake {
            id: 0,
            waiter: waiter.to_string(),
            ids: ids.to_vec(),
            any_of,
            finished: finished.to_vec(),
            seen,
            due_at: Some(due_at),
            created_at: (self.inner.clock)(),
        };
        if let Some(open) = store.open_wake_on(waiter, ids)? {
            return store.renew_wake(open, &wake);
        }
        if store.count_wakes(waiter)? >= OPEN_REQUESTS {
            return Err(Error::conflict(format!(
                "{waiter} already has {OPEN_REQUESTS} open wake requests"
            )));
        }
        store.insert_wake(&wake)
    }

    pub fn receivers_holding(
        &self,
        from: &str,
    ) -> Result<std::collections::HashSet<String>, Error> {
        Ok(lock(&self.inner.store)
            .pending_all()?
            .into_iter()
            .filter(|message| message.from.id == from)
            .map(|message| message.to)
            .collect())
    }

    pub fn receivers_unwritten(
        &self,
        from: &str,
    ) -> Result<std::collections::HashSet<String>, Error> {
        let now = (self.inner.clock)();
        Ok(lock(&self.inner.store)
            .pending_all()?
            .into_iter()
            .filter(|message| {
                message.from.id == from
                    && now - message.at >= crate::failure::IDLE_UNWRITTEN_AFTER_MS
            })
            .map(|message| message.to)
            .collect())
    }

    pub fn open_waits(&self) -> Result<Vec<(String, Option<String>)>, Error> {
        let store = lock(&self.inner.store);
        let mut waits: Vec<(String, Option<String>)> = store
            .wakes()?
            .into_iter()
            .map(|wake| (wake.waiter, None))
            .collect();
        let all = store.list()?;
        for question in all.iter().filter(|m| {
            m.kind == MessageKind::Question
                && m.from.kind == contracts::ActorKind::Agent
                && m.status != contracts::message::MessageStatus::Dropped
        }) {
            let answered = all
                .iter()
                .any(|a| a.reply_to == Some(question.id) && a.from.id == question.to);
            if !answered {
                waits.push((question.from.id.clone(), Some(question.to.clone())));
            }
        }
        Ok(waits)
    }

    pub fn wakes(&self) -> Result<Vec<Wake>, Error> {
        lock(&self.inner.store).wakes()
    }

    pub fn assign_missing_due(&self, id: u32) -> Result<(), Error> {
        let due_at = self
            .now_ms()
            .saturating_add(i64::from(DEFAULT_WITHIN_MIN) * MINUTE_MS);
        lock(&self.inner.store).set_due_if_missing(id, due_at)
    }

    pub fn wake(&self, id: u32) -> Result<Option<Wake>, Error> {
        lock(&self.inner.store).wake(id)
    }

    pub fn keep_wake(&self, id: u32, finished: &[String], seen: u64) -> Result<(), Error> {
        lock(&self.inner.store).update_wake(id, finished, seen)
    }

    pub fn drop_wakes_of(&self, waiter: &str) -> Result<(), Error> {
        lock(&self.inner.store).delete_wakes_of(waiter)
    }

    pub async fn fire_wake(
        &self,
        wake: u32,
        to: &str,
        ids: Vec<String>,
        body: String,
    ) -> Result<bool, Error> {
        let ctx = Ctx {
            actor: Actor::daemon(),
            bus: self.inner.bus.clone(),
            touches: std::sync::Arc::clone(&self.inner.touches),
        };
        let params = SendParams {
            to: to.to_owned(),
            kind: MessageKind::Note,
            body,
            reply_to: None,
            urgent: None,
        };
        match self
            .send_message_with(
                &ctx,
                params,
                false,
                Payload::Wake { ids },
                Some(Ending::Wake(wake)),
                None,
            )
            .await
        {
            Ok(_) => Ok(true),
            Err(err) if err.to_string() == GONE => Ok(false),
            Err(err) => Err(err),
        }
    }

    pub async fn end_wake(&self, wake: u32, to: &str, body: Option<String>) -> Result<bool, Error> {
        let Some(body) = body else {
            return lock(&self.inner.store).delete_wake(wake);
        };
        self.end_with_note(Ending::Wake(wake), to, body).await
    }

    pub async fn end_ask(
        &self,
        message: u32,
        to: &str,
        body: Option<String>,
    ) -> Result<bool, Error> {
        let Some(body) = body else {
            return lock(&self.inner.store).end_ask(message);
        };
        self.end_with_note(Ending::Ask(message), to, body).await
    }

    async fn end_with_note(&self, ending: Ending, to: &str, body: String) -> Result<bool, Error> {
        let ctx = Ctx {
            actor: Actor::daemon(),
            bus: self.inner.bus.clone(),
            touches: std::sync::Arc::clone(&self.inner.touches),
        };
        let params = SendParams {
            to: to.to_owned(),
            kind: MessageKind::Note,
            body,
            reply_to: None,
            urgent: None,
        };
        match self
            .send_message_with(&ctx, params, false, Payload::Note, Some(ending), None)
            .await
        {
            Ok(_) => Ok(true),
            Err(err) if err.to_string() == GONE => Ok(false),
            Err(err) => Err(err),
        }
    }

    pub fn ended_asks(&self) -> Result<Vec<u32>, Error> {
        lock(&self.inner.store).ended_asks()
    }

    pub async fn note_attention(
        &self,
        parent: &str,
        child: &str,
        entry: &DigestEntry,
    ) -> Result<(), Error> {
        let ctx = Ctx {
            actor: Actor::daemon(),
            bus: self.inner.bus.clone(),
            touches: std::sync::Arc::clone(&self.inner.touches),
        };
        let (entry, stands_for) = crate::pushes::take_waiting(&self.inner, parent, entry).await;
        let mut body = crate::pushes::counted(&crate::digest::push_body(&entry), stands_for);
        let mut payload = Payload::Digest {
            entries: vec![entry.clone()],
            stands_for,
            as_of: Vec::new(),
        };
        if body.len() > crate::pushes::ROLLUP_BYTES {
            let alone = [(child.to_owned(), entry.clone(), stands_for)];
            let rollup = crate::pushes::rollup_body(&alone);
            (body, payload) = crate::pushes::kept_in_full(&self.inner, parent, rollup)?;
        }
        let params = SendParams {
            to: parent.to_owned(),
            kind: MessageKind::Note,
            body,
            reply_to: None,
            urgent: None,
        };
        let sent = self.send_message(&ctx, params, false, payload).await;
        if sent.is_err() {
            for _ in 0..stands_for {
                crate::pushes::push(&self.inner, parent, child, &entry, true).await;
            }
        }
        sent.map(drop)
    }

    pub(crate) fn end_inside(
        &self,
        store: &crate::store::Store,
        ending: Ending,
    ) -> Result<(), Error> {
        let ended = match ending {
            Ending::Wake(wake) => store.delete_wake(wake)?,
            Ending::Ask(message) => store.end_ask(message)?,
        };
        if ended {
            Ok(())
        } else {
            Err(Error::conflict(GONE))
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};

    use async_trait::async_trait;
    use contracts::agent::{DigestEntry, NodeKind};
    use contracts::{Kind, Status};
    use provenance::Touches;
    use rpc::{Bus, Ctx, Module, RpcError};
    use serde_json::Value;

    use super::*;
    use crate::Env;

    struct StaticRail(Vec<contracts::agent::RailNode>);

    #[async_trait]
    impl Module for StaticRail {
        fn namespaces(&self) -> &'static [&'static str] {
            &["agent", "rail"]
        }

        async fn call(&self, _ctx: &Ctx, method: &str, _params: Value) -> Result<Value, RpcError> {
            match method {
                "rail.tree" => Ok(serde_json::to_value(&self.0).unwrap()),
                _ => Err(RpcError::method_not_found(method)),
            }
        }
    }

    fn live_agent(id: &str, kind: Kind) -> contracts::agent::RailNode {
        let mut node = crate::tests::node(
            id,
            NodeKind::Agent,
            false,
            Some(Status {
                kind,
                label: "working".into(),
                since: 0,
                finished: "0".into(),
                waiting: None,
            }),
        );
        if let Some(door) = node.door_mut() {
            door.attempt = Some(contracts::agent::Ordinal::first());
            door.status_revision = Some(contracts::agent::Ordinal::first());
            door.terminal_id = Some(format!("t-{id}"));
        }
        node
    }

    fn open_messages(
        dir: &std::path::Path,
        clock: Arc<AtomicI64>,
        fail_wake: Arc<AtomicBool>,
    ) -> Messages {
        let rail = Arc::new(StaticRail(vec![
            live_agent("w", Kind::Idle),
            live_agent("c", Kind::Working),
        ]));
        let env = Env {
            touches: Arc::new(Touches::in_memory().unwrap()),
            clock: Arc::new(move || clock.load(Ordering::SeqCst)),
            fault: Arc::new(move |op| {
                if op == "wake" && fail_wake.load(Ordering::SeqCst) {
                    Err(Error::internal("injected fault in wake"))
                } else {
                    Ok(())
                }
            }),
        };
        Messages::open_with(dir, Bus::new(), rail, env).unwrap()
    }

    #[test]
    fn b56a_within_sets_the_due_time_and_60_is_the_default() {
        let dir = tempfile::tempdir().unwrap();
        let clock = Arc::new(AtomicI64::new(10_000));
        let messages = open_messages(
            dir.path(),
            Arc::clone(&clock),
            Arc::new(AtomicBool::new(false)),
        );

        let explicit = messages
            .save_wake("w", &["c1".into()], false, &[], 1, Some(5))
            .unwrap();
        assert_eq!(explicit.due_at, Some(10_000 + 5 * MINUTE_MS));

        clock.store(25_000, Ordering::SeqCst);
        let default = messages
            .save_wake("w", &["c2".into()], false, &[], 2, None)
            .unwrap();
        assert_eq!(default.due_at, Some(25_000 + 60 * MINUTE_MS));

        let min = messages
            .save_wake("w", &["c3".into()], false, &[], 3, Some(1))
            .unwrap();
        assert_eq!(min.due_at, Some(25_000 + MINUTE_MS));

        let max = messages
            .save_wake("w", &["c4".into()], false, &[], 4, Some(1440))
            .unwrap();
        assert_eq!(max.due_at, Some(25_000 + 1440 * MINUTE_MS));

        for bad in [0, 1441] {
            let err = messages
                .save_wake("w", &["c".into()], false, &[], 5, Some(bad))
                .unwrap_err();
            assert!(matches!(err, Error::InvalidParams(_)), "{bad}: {err}");
        }
        assert_eq!(messages.wakes().unwrap().len(), 4);
    }

    #[tokio::test]
    async fn b56b_the_deadline_note_is_outside_b22_and_b1s_32() {
        let dir = tempfile::tempdir().unwrap();
        let messages = open_messages(
            dir.path(),
            Arc::new(AtomicI64::new(1_000)),
            Arc::new(AtomicBool::new(false)),
        );
        let user = rpc::Ctx {
            actor: contracts::Actor::user(),
            bus: Bus::new(),
            touches: Arc::new(Touches::in_memory().unwrap()),
        };
        for i in 0..32 {
            let note = serde_json::json!({"to": "w", "kind": "note", "body": format!("fill-{i}")});
            messages.call(&user, "message.send", note).await.unwrap();
        }
        for seen in 0..10 {
            let wake = messages
                .save_wake("w", &[format!("c{seen}")], false, &[], seen, Some(1))
                .unwrap();
            let fired = messages
                .fire_wake(wake.id, "w", wake.ids.clone(), "[wake] deadline\n".into())
                .await
                .unwrap();
            assert!(fired, "wake {seen}");
        }
        assert_eq!(messages.store().unwrap().list().unwrap().len(), 42);
    }

    #[tokio::test]
    async fn b56b_the_deadline_firing_is_the_one_write_of_b42() {
        let dir = tempfile::tempdir().unwrap();
        let clock = Arc::new(AtomicI64::new(1_000));
        let fail = Arc::new(AtomicBool::new(true));
        let messages = open_messages(dir.path(), clock, Arc::clone(&fail));

        let wake = messages
            .save_wake("w", &["c".into()], false, &[], 0, Some(5))
            .unwrap();
        let body = deadline_body(&[(
            DigestEntry {
                name: "alpha".into(),
                kind: Kind::Working,
                earlier: Vec::new(),
                answered: false,
                last: "building".into(),
                todos: 0,
                link: None,
                pads: Vec::new(),
            },
            7,
        )]);
        assert!(body.starts_with("[wake] deadline\n"), "{body}");
        assert!(
            body.contains("alpha is working\n  held: 7m\n  last: building"),
            "{body}"
        );

        let err = messages
            .fire_wake(wake.id, "w", vec!["c".into()], body.clone())
            .await
            .unwrap_err();
        assert!(err.to_string().contains("injected fault in wake"), "{err}");
        assert!(
            messages.wake(wake.id).unwrap().is_some(),
            "wake stayed open after rollback"
        );
        assert!(
            messages.store().unwrap().list().unwrap().is_empty(),
            "no message created on rollback"
        );

        fail.store(false, Ordering::SeqCst);
        let fired = messages
            .fire_wake(wake.id, "w", vec!["c".into()], body.clone())
            .await
            .unwrap();
        assert!(fired);
        assert!(
            messages.wake(wake.id).unwrap().is_none(),
            "wake removed on commit"
        );
        let saved = messages.store().unwrap().list().unwrap();
        assert_eq!(saved.len(), 1);
        assert_eq!(saved[0].body, body);
        assert!(
            !messages
                .fire_wake(wake.id, "w", vec!["c".into()], body)
                .await
                .unwrap()
        );
        assert_eq!(messages.store().unwrap().list().unwrap().len(), 1);
    }

    fn ask(
        messages: &Messages,
        waiter: &str,
        ids: &[&str],
        any_of: bool,
        finished: &[&str],
        within: Option<u32>,
    ) -> Result<Wake, Error> {
        let own = |list: &[&str]| list.iter().map(|id| (*id).to_owned()).collect::<Vec<_>>();
        messages.save_wake(waiter, &own(ids), any_of, &own(finished), 0, within)
    }

    fn quiet_messages(clock: &Arc<AtomicI64>) -> (tempfile::TempDir, Messages) {
        let dir = tempfile::tempdir().unwrap();
        let messages = open_messages(
            dir.path(),
            Arc::clone(clock),
            Arc::new(AtomicBool::new(false)),
        );
        (dir, messages)
    }

    #[test]
    fn rpw1_a_repeat_keeps_the_id_and_saves_no_second_request() {
        let (_dir, messages) = quiet_messages(&Arc::new(AtomicI64::new(1_000)));
        let first = ask(&messages, "w", &["a"], false, &[], None).unwrap();
        let other = ask(&messages, "w", &["b"], false, &[], None).unwrap();
        let again = ask(&messages, "w", &["a"], false, &[], None).unwrap();
        assert_eq!(again.id, first.id);
        let open = messages.wakes().unwrap();
        assert_eq!(
            open.iter().map(|wake| wake.id).collect::<Vec<_>>(),
            vec![first.id, other.id]
        );
    }

    #[test]
    fn rpw1_the_same_ids_in_another_order_are_the_same_request() {
        let (_dir, messages) = quiet_messages(&Arc::new(AtomicI64::new(1_000)));
        let first = ask(&messages, "w", &["a", "b"], false, &[], None).unwrap();
        let again = ask(&messages, "w", &["b", "a"], false, &[], None).unwrap();
        assert_eq!(again.id, first.id);
        assert_eq!(messages.wakes().unwrap().len(), 1);
    }

    #[test]
    fn rpw1_two_calls_at_one_moment_leave_one_request() {
        let (_dir, messages) = quiet_messages(&Arc::new(AtomicI64::new(1_000)));
        let ids: Vec<u32> = std::thread::scope(|scope| {
            let calls: Vec<_> = (0..8)
                .map(|_| scope.spawn(|| ask(&messages, "w", &["a"], false, &[], None).unwrap().id))
                .collect();
            calls.into_iter().map(|call| call.join().unwrap()).collect()
        });
        assert!(ids.iter().all(|id| *id == ids[0]), "{ids:?}");
        assert_eq!(messages.wakes().unwrap().len(), 1);
    }

    #[test]
    fn rpw1_two_waiters_hold_one_request_each() {
        let (_dir, messages) = quiet_messages(&Arc::new(AtomicI64::new(1_000)));
        let one = ask(&messages, "w", &["a"], false, &[], None).unwrap();
        let two = ask(&messages, "x", &["a"], false, &[], None).unwrap();
        assert_ne!(one.id, two.id);
        assert_eq!(messages.wakes().unwrap().len(), 2);
    }

    #[test]
    fn rpw2_a_sooner_within_on_the_repeat_moves_the_due_time_earlier() {
        let clock = Arc::new(AtomicI64::new(1_000));
        let (_dir, messages) = quiet_messages(&clock);
        let first = ask(&messages, "w", &["a"], false, &[], Some(30)).unwrap();
        assert_eq!(first.due_at, Some(1_000 + 30 * MINUTE_MS));
        clock.store(2_000, Ordering::SeqCst);
        let again = ask(&messages, "w", &["a"], false, &[], Some(5)).unwrap();
        assert_eq!(again.due_at, Some(2_000 + 5 * MINUTE_MS));
        assert_eq!(messages.wakes().unwrap()[0].due_at, again.due_at);
    }

    #[test]
    fn rpw2_an_omitted_within_is_60_from_the_repeat() {
        let clock = Arc::new(AtomicI64::new(1_000));
        let (_dir, messages) = quiet_messages(&clock);
        ask(&messages, "w", &["a"], false, &[], Some(5)).unwrap();
        clock.store(9_000, Ordering::SeqCst);
        let again = ask(&messages, "w", &["a"], false, &[], None).unwrap();
        assert_eq!(again.due_at, Some(9_000 + 60 * MINUTE_MS));
    }

    #[test]
    fn rpw2_the_repeats_any_replaces_the_old_one() {
        let (_dir, messages) = quiet_messages(&Arc::new(AtomicI64::new(1_000)));
        let first = ask(&messages, "w", &["a", "b"], true, &[], None).unwrap();
        assert!(first.any_of);
        let again = ask(&messages, "w", &["a", "b"], false, &[], None).unwrap();
        assert!(!again.any_of);
        let third = ask(&messages, "w", &["a", "b"], true, &[], None).unwrap();
        assert!(third.any_of);
        assert_eq!(messages.wakes().unwrap().len(), 1);
    }

    #[test]
    fn rpw2_an_agent_that_finished_and_works_again_must_finish_again() {
        let (_dir, messages) = quiet_messages(&Arc::new(AtomicI64::new(1_000)));
        let first = ask(&messages, "w", &["a"], false, &["a"], None).unwrap();
        assert!(first.holds());
        let again = ask(&messages, "w", &["a"], false, &[], None).unwrap();
        assert_eq!(again.id, first.id);
        assert!(again.finished.is_empty());
        assert!(!again.holds());
    }

    #[tokio::test]
    async fn rpw2_a_repeat_whose_condition_holds_fires_once_and_returns_fired_true() {
        let (_dir, messages) = quiet_messages(&Arc::new(AtomicI64::new(1_000)));
        let first = ask(&messages, "w", &["a"], false, &[], None).unwrap();
        let again = ask(&messages, "w", &["a"], false, &["a"], None).unwrap();
        assert_eq!(again.id, first.id);
        assert!(again.holds());
        let body = note_body(&[]);
        assert!(
            messages
                .fire_wake(again.id, "w", vec!["a".into()], body.clone())
                .await
                .unwrap()
        );
        assert!(messages.wake(again.id).unwrap().is_none());
        assert!(
            !messages
                .fire_wake(again.id, "w", vec!["a".into()], body)
                .await
                .unwrap()
        );
        assert_eq!(messages.store().unwrap().list().unwrap().len(), 1);
    }

    #[test]
    fn rpw3_overlapping_but_different_lists_are_two_requests() {
        let (_dir, messages) = quiet_messages(&Arc::new(AtomicI64::new(1_000)));
        let one = ask(&messages, "w", &["a"], false, &[], None).unwrap();
        let two = ask(&messages, "w", &["a", "b"], false, &[], None).unwrap();
        assert_ne!(one.id, two.id);
        assert_eq!(messages.wakes().unwrap().len(), 2);
    }

    #[test]
    fn rpw3_a_repeat_at_eight_open_is_accepted_and_a_ninth_list_is_conflict() {
        let (_dir, messages) = quiet_messages(&Arc::new(AtomicI64::new(1_000)));
        let names: Vec<String> = (0..9).map(|n| format!("c{n}")).collect();
        for name in &names[..8] {
            ask(&messages, "w", &[name], false, &[], None).unwrap();
        }
        ask(&messages, "w", &["c3"], false, &[], None).unwrap();
        assert_eq!(messages.wakes().unwrap().len(), 8);
        let err = ask(&messages, "w", &[&names[8]], false, &[], None).unwrap_err();
        assert!(matches!(err, Error::Conflict(_)), "{err}");
        assert_eq!(messages.wakes().unwrap().len(), 8);
    }

    #[tokio::test]
    async fn rpw3_a_repeat_after_a_firing_or_a_stop_is_a_new_request() {
        let (_dir, messages) = quiet_messages(&Arc::new(AtomicI64::new(1_000)));
        let first = ask(&messages, "w", &["a"], false, &["a"], None).unwrap();
        messages
            .fire_wake(first.id, "w", vec!["a".into()], note_body(&[]))
            .await
            .unwrap();
        let second = ask(&messages, "w", &["a"], false, &[], None).unwrap();
        assert_ne!(second.id, first.id);
        assert!(messages.end_wake(second.id, "w", None).await.unwrap());
        let third = ask(&messages, "w", &["a"], false, &[], None).unwrap();
        assert_ne!(third.id, second.id);
        assert_eq!(messages.wakes().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn aw3_a_failed_note_leaves_the_ask_open() {
        let dir = tempfile::tempdir().unwrap();
        let fail = Arc::new(AtomicBool::new(true));
        let messages = open_messages(
            dir.path(),
            Arc::new(AtomicI64::new(1_000)),
            Arc::clone(&fail),
        );
        let note = || Some("stopped".to_owned());

        messages.end_ask(7, "w", note()).await.unwrap_err();
        assert!(messages.ended_asks().unwrap().is_empty());

        fail.store(false, Ordering::SeqCst);
        assert!(messages.end_ask(7, "w", note()).await.unwrap());
        assert!(!messages.end_ask(7, "w", note()).await.unwrap());
        assert_eq!(messages.store().unwrap().list().unwrap().len(), 1);
    }
}
