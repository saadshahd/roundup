use crate::step::{Effect, Event, State, step};
use contracts::ActorKind;
use contracts::message::{Delivery, Message, MessageStatus};

pub(crate) fn view(pending: &[Message]) -> State {
    State {
        queue: pending.iter().map(|m| m.id).collect(),
        users: pending
            .iter()
            .filter(|m| m.from.kind == ActorKind::User)
            .map(|m| m.id)
            .collect(),
        ..State::default()
    }
}

pub(crate) fn send_status(from_user: bool, route: Delivery) -> MessageStatus {
    let (after, _) = step(&State::default(), Event::Send { from_user, route });
    if after.dropped.contains(&1) {
        MessageStatus::Dropped
    } else {
        MessageStatus::Pending
    }
}

pub(crate) fn gone_drops(open: &[Message]) -> Vec<u32> {
    step(&view(open), Event::ReceiverExit).0.dropped
}

pub(crate) fn idle_batch(pending: &[Message]) -> Vec<u32> {
    let (_, effects) = step(&view(pending), Event::Idle);
    effects.iter().map(|Effect::Type(id)| *id).collect()
}

pub(crate) fn user_drop_moves(pending: &[Message], id: u32) -> bool {
    step(&view(pending), Event::UserDrop(id))
        .0
        .dropped
        .contains(&id)
}

pub(crate) fn are_quiet_digests(
    (given, history): (&[Message], &crate::pushes::Payloads),
    (pending, payloads): (&[Message], &crate::pushes::Payloads),
) -> bool {
    use contracts::Kind;
    use std::collections::HashMap;

    let mut entries = Vec::new();
    for message in pending {
        if crate::pushes::is_passive(message) {
            continue;
        }
        let parsed = payloads.of(message).entries();
        if parsed.is_empty() {
            return false;
        }
        entries.extend(parsed);
    }
    let mut before: HashMap<&str, Option<&contracts::agent::DigestEntry>> =
        entries.iter().map(|e| (e.name.as_str(), None)).collect();
    let mut unresolved = before.len();
    for message in given.iter().rev() {
        if unresolved == 0 {
            break;
        }
        let seen = history.of(message).entries();
        if seen.is_empty() {
            continue;
        }
        #[cfg(test)]
        HISTORY_PARSES.with_borrow_mut(|ids| ids.push(message.id));
        for entry in seen {
            if let Some(prior) = before.get_mut(entry.name.as_str())
                && prior.is_none()
            {
                *prior = Some(entry);
                unresolved -= 1;
            }
        }
    }
    entries.iter().all(|entry| {
        let prior = before.get(entry.name.as_str()).and_then(Option::as_ref);
        let alarming = matches!(entry.kind, Kind::Error | Kind::NeedsYou)
            && prior.map(|e| e.kind) != Some(entry.kind);
        let new_last = prior.map_or(!entry.last.is_empty(), |e| e.last != entry.last);
        let todo_done = prior.is_some_and(|e| entry.todos < e.todos);
        !(alarming || new_last || todo_done)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::digest::push_body;
    use contracts::agent::DigestEntry;
    use contracts::message::MessageKind;
    use contracts::{Actor, Kind};

    fn entry(kind: Kind, last: &str, todos: u32) -> DigestEntry {
        DigestEntry {
            name: "c".into(),
            kind,
            last: last.into(),
            todos,
            link: None,
            pads: vec![],
        }
    }

    use crate::pushes::{Payload, Payloads};

    fn typed(messages: &[(Message, Vec<DigestEntry>)]) -> (Vec<Message>, Payloads) {
        let payloads = messages
            .iter()
            .map(|(m, entries)| {
                let payload = Payload::Digest {
                    entries: entries.clone(),
                    stands_for: 1,
                    as_of: Vec::new(),
                };
                (m.id, payload)
            })
            .collect();
        (
            messages.iter().map(|(m, _)| m.clone()).collect(),
            Payloads(payloads),
        )
    }

    fn digest(id: u32, status: MessageStatus, entry: &DigestEntry) -> Message {
        Message {
            id,
            from: Actor::daemon(),
            to: "top".into(),
            kind: MessageKind::Note,
            body: push_body(entry),
            reply_to: None,
            status,
            reason: None,
            waiting: None,
            resent: false,
            at: 0,
        }
    }

    #[test]
    fn b5640b_history_is_parsed_once_per_batch() {
        let old = entry(Kind::Working, "old", 4);
        let current = entry(Kind::Working, "current", 2);
        let mut other = entry(Kind::Error, "second", 3);
        other.name = "other".into();
        let (given, history) = typed(&[
            (digest(1, MessageStatus::Delivered, &old), vec![old.clone()]),
            (
                digest(2, MessageStatus::Delivered, &current),
                vec![current.clone(), old.clone()],
            ),
            (
                digest(3, MessageStatus::Delivered, &other),
                vec![other.clone()],
            ),
            (digest(4, MessageStatus::Delivered, &other), vec![]),
        ]);
        let mut absent = entry(Kind::Idle, "", 7);
        absent.name = "absent".into();
        for (extra, quiet) in [
            (absent.clone(), true),
            (other.clone(), true),
            (entry(Kind::Idle, "current", 9), true),
            (
                {
                    absent.last = "new".into();
                    absent
                },
                false,
            ),
        ] {
            let (pending, payloads) = typed(&[
                (
                    digest(10, MessageStatus::Pending, &current),
                    vec![current.clone()],
                ),
                (
                    digest(11, MessageStatus::Pending, &current),
                    vec![current.clone()],
                ),
                (
                    digest(12, MessageStatus::Pending, &extra),
                    vec![extra.clone()],
                ),
            ]);
            HISTORY_PARSES.with_borrow_mut(Vec::clear);
            assert_eq!(
                are_quiet_digests((&given, &history), (&pending, &payloads)),
                quiet
            );
            let parsed = HISTORY_PARSES.with_borrow(Clone::clone);
            for message in &given {
                assert!(
                    parsed.iter().filter(|id| **id == message.id).count() <= 1,
                    "{parsed:?}"
                );
            }
        }
        let (empty, payloads) = typed(&[(digest(13, MessageStatus::Pending, &current), vec![])]);
        assert!(!are_quiet_digests((&given, &history), (&empty, &payloads)));
    }

    #[test]
    fn a_digest_with_news_is_not_quiet() {
        let first = entry(Kind::Working, "a", 2);
        let (given, history) = typed(&[(
            digest(1, MessageStatus::Delivered, &first),
            vec![first.clone()],
        )]);
        for next in [
            entry(Kind::Working, "b", 2),
            entry(Kind::Working, "a", 1),
            entry(Kind::Error, "a", 2),
            entry(Kind::NeedsYou, "a", 2),
        ] {
            let (pending, payloads) =
                typed(&[(digest(2, MessageStatus::Pending, &next), vec![next.clone()])]);
            assert!(
                !are_quiet_digests((&given, &history), (&pending, &payloads)),
                "{}",
                pending[0].body
            );
        }
    }
}

#[cfg(test)]
thread_local! {
    static HISTORY_PARSES: std::cell::RefCell<Vec<u32>> = const { std::cell::RefCell::new(Vec::new()) };
}
